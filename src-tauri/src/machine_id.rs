use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::integrity::IntegrityKey;
pub use crate::model::BackupError;
use crate::model::{
    canonical_guid, generate_random_guid, now_millis, validate_new_target, BackupListItem,
    BackupReason, BackupRecord, OperationJournal, OperationKind, OperationStage, PendingPreview,
    RawRegistryValue, RecoveryReport, TransactionOutcome, TransactionStatus,
};
use crate::registry::{default_registry, RegistryBackend};
use crate::storage::{
    acknowledge_recovery_report, export_bundle, import_bundle, read_journal, read_recovery_report,
    write_journal, write_recovery_report, BackupStore, DataPaths, ExportResult, ImportResult,
};
use fs2::FileExt;
use lazy_static::lazy_static;

const PREVIEW_TTL_MS: u64 = 5 * 60 * 1000;

lazy_static! {
    static ref GLOBAL_SERVICE: Result<MachineIdService, String> =
        MachineIdService::new_default().map_err(|error| error.to_string());
}

pub fn service() -> Result<&'static MachineIdService, BackupError> {
    GLOBAL_SERVICE
        .as_ref()
        .map_err(|message| BackupError::StorageError(message.clone()))
}

struct OperationGuard<'a> {
    _mutex: MutexGuard<'a, ()>,
    file: fs::File,
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

pub struct MachineIdService {
    registry: Arc<dyn RegistryBackend>,
    paths: DataPaths,
    integrity: IntegrityKey,
    allow_elevation: bool,
    operation_lock: Mutex<()>,
    pending_preview: Mutex<Option<PendingPreview>>,
}

impl MachineIdService {
    pub fn new(
        registry: Arc<dyn RegistryBackend>,
        paths: DataPaths,
        integrity: IntegrityKey,
    ) -> Self {
        Self {
            registry,
            paths,
            integrity,
            allow_elevation: false,
            operation_lock: Mutex::new(()),
            pending_preview: Mutex::new(None),
        }
    }

    pub fn new_default() -> Result<Self, BackupError> {
        let paths = DataPaths::at(crate::storage::default_data_root()?);
        paths.ensure()?;
        let (integrity, _key_created) = IntegrityKey::load_or_create(&paths.integrity_key())?;
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let legacy = dir.join(".data").join("backups.json");
                if legacy.exists() {
                    // Best-effort one-time import; a corrupt legacy file must
                    // never prevent the new per-user store from opening.
                    let _ = crate::storage::migrate_legacy_backups(&legacy, &paths, &integrity);
                }
            }
        }
        let mut service = Self::new(default_registry(), paths, integrity);
        service.allow_elevation = true;
        Ok(service)
    }

    fn storage_error(error: std::io::Error, context: &str) -> BackupError {
        BackupError::StorageError(format!("{context}: {error}"))
    }

    pub fn data_paths(&self) -> &DataPaths {
        &self.paths
    }

    pub fn integrity_key(&self) -> &IntegrityKey {
        &self.integrity
    }

    fn lock_operation(&self) -> Result<OperationGuard<'_>, BackupError> {
        self.paths.ensure()?;
        let mutex = self
            .operation_lock
            .lock()
            .map_err(|_| BackupError::OperationBusy)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.paths.lock_file())
            .map_err(|error| Self::storage_error(error, "无法打开操作锁"))?;
        FileExt::try_lock_exclusive(&file).map_err(|_| BackupError::OperationBusy)?;
        Ok(OperationGuard {
            _mutex: mutex,
            file,
        })
    }

    fn item_for(&self, record: &BackupRecord, current_guid: Option<&str>) -> BackupListItem {
        let note = BackupStore::load(&self.paths)
            .ok()
            .and_then(|store| store.notes.get(&record.id).cloned());
        let verification = self.integrity.verify_record(record);
        let valid = verification.is_ok();
        let equals_current = valid && current_guid == Some(record.guid.as_str());
        BackupListItem {
            record: record.clone(),
            description: note,
            valid,
            error: verification.err().map(|error| error.to_string()),
            restorable: valid,
            equals_current,
        }
    }

    fn append_record_locked(
        &self,
        record: &BackupRecord,
        description: Option<&str>,
        current_guid: Option<&str>,
    ) -> Result<BackupListItem, BackupError> {
        self.integrity.verify_record(record)?;
        let mut store = BackupStore::load(&self.paths)?;
        if let Some(existing) = store.find(&record.id) {
            if existing == record {
                return Ok(self.item_for(existing, current_guid));
            }
            return Err(BackupError::InvalidBackup(format!(
                "记录 ID 冲突且内容不同: {}",
                record.id
            )));
        }
        store.backups.push(record.clone());
        if let Some(text) = description.map(str::trim).filter(|text| !text.is_empty()) {
            store
                .notes
                .insert(record.id.clone(), text.chars().take(200).collect());
        }
        store.save(&self.paths)?;
        let reloaded = BackupStore::load(&self.paths)?;
        let saved = reloaded
            .find(&record.id)
            .ok_or_else(|| BackupError::InvalidBackup("备份写入后无法在库中找到".into()))?;
        self.integrity.verify_record(saved)?;
        Ok(self.item_for(saved, current_guid))
    }

    fn new_id(prefix: &str) -> Result<String, BackupError> {
        Ok(format!(
            "{}_{}",
            prefix,
            generate_random_guid()?.to_lowercase()
        ))
    }

    pub fn read_current_guid(&self) -> Result<(String, String), BackupError> {
        let value = self.registry.read_raw()?;
        let guid = value
            .as_guid()
            .ok_or_else(|| BackupError::UnsupportedOriginal("当前值不是标准 REG_SZ GUID".into()))?;
        Ok((guid, crate::model::REGISTRY_SOURCE.to_string()))
    }

    pub fn preview_random_guid(&self) -> Result<PendingPreview, BackupError> {
        let current = self
            .registry
            .read_raw()
            .ok()
            .and_then(|value| value.as_guid());
        let mut guid = generate_random_guid()?;
        for _ in 0..4 {
            if current.as_deref() != Some(guid.as_str()) {
                break;
            }
            guid = generate_random_guid()?;
        }
        let preview = PendingPreview {
            preview_id: Self::new_id("preview")?,
            guid,
            expires_at: now_millis() + PREVIEW_TTL_MS,
        };
        *self
            .pending_preview
            .lock()
            .map_err(|_| BackupError::OperationBusy)? = Some(preview.clone());
        Ok(preview)
    }

    fn consume_preview(&self, preview_id: &str) -> Result<PendingPreview, BackupError> {
        let mut pending = self
            .pending_preview
            .lock()
            .map_err(|_| BackupError::OperationBusy)?;
        let Some(current) = pending.as_ref() else {
            return Err(BackupError::PreviewNotFound);
        };
        if current.preview_id != preview_id {
            return Err(BackupError::PreviewNotFound);
        }
        let taken = pending.take().ok_or(BackupError::PreviewNotFound)?;
        if now_millis() >= taken.expires_at {
            return Err(BackupError::PreviewExpired);
        }
        Ok(taken)
    }

    pub fn generate_from_preview(
        &self,
        preview_id: &str,
        description: Option<String>,
    ) -> Result<TransactionOutcome, BackupError> {
        let preview = self.consume_preview(preview_id)?;
        let target_normalized = validate_new_target(&preview.guid)?;
        let target = RawRegistryValue::from_guid(&target_normalized);
        match self.registry.check_write_access() {
            Ok(()) => {}
            Err(BackupError::InsufficientPermissions) if self.allow_elevation => {
                return crate::helper::run_elevated_operation(
                    self,
                    OperationKind::Generate,
                    Some(target_normalized),
                    None,
                    description,
                );
            }
            Err(error) => return Err(error),
        }
        let guard = self.lock_operation()?;
        self.execute_transaction_locked(
            OperationKind::Generate,
            target,
            target_normalized,
            description,
            &guard,
        )
    }

    pub fn create_manual_backup(
        &self,
        description: Option<String>,
    ) -> Result<BackupListItem, BackupError> {
        let _guard = self.lock_operation()?;
        let value = self.registry.read_raw()?;
        let guid = value
            .as_guid()
            .ok_or_else(|| BackupError::UnsupportedOriginal("当前值不是标准 REG_SZ GUID".into()))?;
        let operation_id = Self::new_id("manual")?;
        let record = BackupRecord::new(
            format!("{}_pre", operation_id),
            operation_id,
            &value,
            BackupReason::Manual,
        )?;
        let record = self.integrity.sign_record(record)?;
        self.append_record_locked(&record, description.as_deref(), Some(&guid))
    }

    pub fn list_backups(&self) -> Result<Vec<BackupListItem>, BackupError> {
        let store = BackupStore::load(&self.paths)?;
        let current_guid = self
            .registry
            .read_raw()
            .ok()
            .and_then(|value| value.as_guid());
        Ok(store
            .backups
            .iter()
            .map(|record| self.item_for(record, current_guid.as_deref()))
            .collect())
    }

    pub fn update_backup_description(
        &self,
        id: &str,
        description: Option<String>,
    ) -> Result<BackupListItem, BackupError> {
        let _guard = self.lock_operation()?;
        let mut store = BackupStore::load(&self.paths)?;
        if store.find(id).is_none() {
            return Err(BackupError::BackupNotFound(id.to_string()));
        }
        let normalized = description
            .map(|text| text.trim().chars().take(200).collect::<String>())
            .filter(|text| !text.is_empty());
        match normalized {
            Some(text) => {
                store.notes.insert(id.to_string(), text);
            }
            None => {
                store.notes.remove(id);
            }
        }
        store.save(&self.paths)?;
        let record = store
            .find(id)
            .ok_or_else(|| BackupError::BackupNotFound(id.to_string()))?
            .clone();
        let current_guid = self
            .registry
            .read_raw()
            .ok()
            .and_then(|value| value.as_guid());
        Ok(self.item_for(&record, current_guid.as_deref()))
    }

    pub fn delete_backup(&self, id: &str, confirm_last: bool) -> Result<(), BackupError> {
        let _guard = self.lock_operation()?;
        let mut store = BackupStore::load(&self.paths)?;
        let index = store
            .backups
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| BackupError::BackupNotFound(id.to_string()))?;
        let current_guid = self
            .registry
            .read_raw()
            .ok()
            .and_then(|value| value.as_guid());
        let candidate = &store.backups[index];
        let candidate_is_current = self.integrity.verify_record(candidate).is_ok()
            && current_guid.as_deref() == Some(candidate.guid.as_str());
        let remaining_current = store.backups.iter().enumerate().any(|(idx, record)| {
            idx != index
                && self.integrity.verify_record(record).is_ok()
                && current_guid.as_deref() == Some(record.guid.as_str())
        });
        if !confirm_last && candidate_is_current && !remaining_current {
            return Err(BackupError::LastSafetyBackup);
        }
        store.backups.remove(index);
        store.notes.remove(id);
        store.save(&self.paths)
    }

    pub fn clear_all_backups(&self, confirm_last: bool) -> Result<(), BackupError> {
        let _guard = self.lock_operation()?;
        let mut store = BackupStore::load(&self.paths)?;
        if !confirm_last
            && store
                .backups
                .iter()
                .any(|record| self.integrity.verify_record(record).is_ok())
        {
            return Err(BackupError::LastSafetyBackup);
        }
        store.backups.clear();
        store.notes.clear();
        store.save(&self.paths)
    }

    pub fn export_backups(&self, target: &Path) -> Result<ExportResult, BackupError> {
        let _guard = self.lock_operation()?;
        if target == self.paths.backups() {
            return Err(BackupError::InvalidBackup(
                "导出目标不能覆盖备份库本身".into(),
            ));
        }
        export_bundle(&self.paths, target, &self.integrity)
    }

    pub fn import_backups(&self, source: &Path) -> Result<ImportResult, BackupError> {
        let _guard = self.lock_operation()?;
        import_bundle(&self.paths, source, &self.integrity)
    }

    pub fn write_machine_guid(
        &self,
        new_guid: &str,
        description: Option<String>,
    ) -> Result<TransactionOutcome, BackupError> {
        let target_normalized = validate_new_target(new_guid)?;
        match self.registry.check_write_access() {
            Ok(()) => {}
            Err(BackupError::InsufficientPermissions) if self.allow_elevation => {
                return crate::helper::run_elevated_operation(
                    self,
                    OperationKind::Replace,
                    Some(target_normalized),
                    None,
                    description,
                );
            }
            Err(error) => return Err(error),
        }
        let guard = self.lock_operation()?;
        self.execute_transaction_locked(
            OperationKind::Replace,
            RawRegistryValue::from_guid(&target_normalized),
            target_normalized,
            description,
            &guard,
        )
    }

    pub fn restore_backup(&self, id: &str) -> Result<TransactionOutcome, BackupError> {
        match self.registry.check_write_access() {
            Ok(()) => {}
            Err(BackupError::InsufficientPermissions) if self.allow_elevation => {
                return crate::helper::run_elevated_operation(
                    self,
                    OperationKind::Restore,
                    None,
                    Some(id.to_string()),
                    None,
                );
            }
            Err(error) => return Err(error),
        }
        let guard = self.lock_operation()?;
        let store = BackupStore::load(&self.paths)?;
        let record = store
            .find(id)
            .ok_or_else(|| BackupError::BackupNotFound(id.to_string()))?;
        self.integrity.verify_record(record)?;
        let target = record.raw_value()?;
        let target_normalized = canonical_guid(&record.guid)?;
        self.execute_transaction_locked(
            OperationKind::Restore,
            target,
            target_normalized,
            None,
            &guard,
        )
    }

    fn execute_transaction_locked(
        &self,
        kind: OperationKind,
        target: RawRegistryValue,
        target_normalized: String,
        description: Option<String>,
        _guard: &OperationGuard<'_>,
    ) -> Result<TransactionOutcome, BackupError> {
        if let Some(report) = self.recover_pending_locked()? {
            if report.status == TransactionStatus::Inconsistent {
                return Err(BackupError::PendingRecovery(report.message));
            }
        }

        let original = self.registry.read_raw()?;
        let original_normalized = original
            .as_guid()
            .ok_or_else(|| BackupError::UnsupportedOriginal("当前值不是标准 REG_SZ GUID".into()))?;
        if original_normalized == target_normalized {
            return Err(BackupError::TargetSameAsCurrent);
        }
        self.registry.check_write_access()?;

        let operation_id = Self::new_id("op")?;
        let pre_id = format!("{}_pre", operation_id);
        let pre_record = BackupRecord::new(
            pre_id.clone(),
            operation_id.clone(),
            &original,
            kind.pre_reason(),
        )?;
        let pre_record = self.integrity.sign_record(pre_record)?;
        let pre_item = self.append_record_locked(
            &pre_record,
            description.as_deref(),
            Some(&original_normalized),
        )?;

        let current_before_write = self.registry.read_raw()?;
        if current_before_write != original {
            return Err(BackupError::SourceChanged);
        }

        let mut journal = OperationJournal {
            schema_version: 1,
            operation_id,
            kind,
            stage: OperationStage::Prepared,
            original: original.clone(),
            target: target.clone(),
            original_guid: original_normalized.clone(),
            target_guid: target_normalized.clone(),
            pre_backup_id: pre_id,
            post_backup_id: None,
            created_at: now_millis(),
            updated_at: now_millis(),
            message: None,
        };
        write_journal(&self.paths, &journal)?;

        journal.stage = OperationStage::WriteAttempted;
        journal.updated_at = now_millis();
        write_journal(&self.paths, &journal)?;

        let write_error = self
            .registry
            .write_raw(&target)
            .err()
            .map(|error| error.to_string());
        let actual = self.registry.read_raw().ok();

        if actual.as_ref() == Some(&target) {
            return self.finish_committed(&mut journal, original_normalized, pre_item, write_error);
        }
        if actual.as_ref() == Some(&original) {
            journal.stage = OperationStage::RolledBack;
            journal.updated_at = now_millis();
            journal.message = write_error
                .clone()
                .or_else(|| Some("写入后读回仍是原值".into()));
            let journal_error = write_journal(&self.paths, &journal).err();
            return Ok(self.rolled_back_outcome(
                &original_normalized,
                pre_item,
                write_error.unwrap_or_else(|| "写入未生效，已确认原值未变".to_string()),
                journal_error,
            ));
        }

        journal.stage = OperationStage::RollingBack;
        journal.updated_at = now_millis();
        journal.message = Some("写入后读回不符合预期，正在回滚".into());
        let _ = write_journal(&self.paths, &journal);
        let rollback_error = self
            .registry
            .write_raw(&original)
            .err()
            .map(|error| error.to_string());
        let after_rollback = self.registry.read_raw().ok();
        if after_rollback.as_ref() == Some(&original) {
            journal.stage = OperationStage::RolledBack;
            journal.updated_at = now_millis();
            journal.message = Some("写入值校验失败，已回滚并确认原值".into());
            let journal_error = write_journal(&self.paths, &journal).err();
            let mut detail = "写入后的值校验失败，已自动回滚并确认原值未变".to_string();
            if let Some(error) = write_error {
                detail.push_str(&format!("（写入错误: {error}）"));
            }
            if let Some(error) = rollback_error {
                detail.push_str(&format!("（回滚时报告: {error}，但读回原值一致）"));
            }
            return Ok(self.rolled_back_outcome(
                &original_normalized,
                pre_item,
                detail,
                journal_error,
            ));
        }

        journal.stage = OperationStage::Inconsistent;
        journal.updated_at = now_millis();
        journal.message = Some("回滚后仍无法确认原值，需要人工恢复".into());
        let _ = write_journal(&self.paths, &journal);
        let actual_guid = actual.as_ref().and_then(|value| value.as_guid());
        Ok(TransactionOutcome {
            success: false,
            status: TransactionStatus::Inconsistent,
            previous_guid: original_normalized,
            new_guid: actual_guid.clone().unwrap_or_default(),
            current_guid: actual_guid,
            pre_backup: Some(self.item_for(&pre_record, None)),
            post_backup: None,
            warnings: vec!["当前值不是预期的原值或目标值；请使用备份恢复或联系管理员".into()],
            message: "严重：回滚后未能确认原值，机器码处于不一致状态，请从备份恢复".into(),
        })
    }

    fn rolled_back_outcome(
        &self,
        original_normalized: &str,
        pre_item: BackupListItem,
        message: String,
        journal_error: Option<BackupError>,
    ) -> TransactionOutcome {
        let mut warnings = Vec::new();
        if let Some(error) = journal_error {
            warnings.push(format!("操作日志写入失败，将在下次启动核对: {error}"));
        }
        TransactionOutcome {
            success: false,
            status: TransactionStatus::RolledBack,
            previous_guid: original_normalized.to_string(),
            new_guid: original_normalized.to_string(),
            current_guid: Some(original_normalized.to_string()),
            pre_backup: Some(pre_item),
            post_backup: None,
            warnings,
            message,
        }
    }

    fn finish_committed(
        &self,
        journal: &mut OperationJournal,
        original_normalized: String,
        pre_item: BackupListItem,
        write_error: Option<String>,
    ) -> Result<TransactionOutcome, BackupError> {
        let mut warnings = Vec::new();
        if let Some(error) = write_error {
            warnings.push(format!("写入 API 报告错误，但读回目标值已生效: {error}"));
        }
        journal.stage = OperationStage::Committed;
        journal.updated_at = now_millis();
        journal.message = Some("读回确认目标值已生效".into());
        if let Err(error) = write_journal(&self.paths, journal) {
            warnings.push(format!("操作日志写入失败，将在下次启动核对: {error}"));
        }

        let post_item = match self.ensure_post_record_locked(journal) {
            Ok(item) => item,
            Err(error) => {
                warnings.push(format!("历史记录暂未补齐，将在下次启动重试: {error}"));
                None
            }
        };
        Ok(TransactionOutcome {
            success: true,
            status: TransactionStatus::Committed,
            previous_guid: original_normalized,
            new_guid: journal.target_guid.clone(),
            current_guid: Some(journal.target_guid.clone()),
            pre_backup: Some(pre_item),
            post_backup: post_item,
            warnings,
            message: format!("成功将 MachineGuid 替换为: {}", journal.target_guid),
        })
    }

    fn ensure_post_record_locked(
        &self,
        journal: &mut OperationJournal,
    ) -> Result<Option<BackupListItem>, BackupError> {
        let id = format!("{}_post", journal.operation_id);
        let store = BackupStore::load(&self.paths)?;
        if let Some(existing) = store.find(&id) {
            self.integrity.verify_record(existing)?;
            if journal.post_backup_id.as_deref() != Some(id.as_str()) {
                journal.post_backup_id = Some(id.clone());
                journal.updated_at = now_millis();
                write_journal(&self.paths, journal)?;
            }
            return Ok(Some(self.item_for(existing, Some(&journal.target_guid))));
        }
        let record = BackupRecord::new(
            id.clone(),
            journal.operation_id.clone(),
            &journal.target,
            journal.kind.post_reason(),
        )?;
        let record = self.integrity.sign_record(record)?;
        self.append_record_locked(&record, None, Some(&journal.target_guid))?;
        journal.post_backup_id = Some(id);
        journal.updated_at = now_millis();
        write_journal(&self.paths, journal)?;
        Ok(Some(self.item_for(&record, Some(&journal.target_guid))))
    }

    pub fn recover_pending(&self) -> Result<Option<RecoveryReport>, BackupError> {
        let _guard = self.lock_operation()?;
        self.recover_pending_locked()
    }

    pub fn read_recovery_report(&self) -> Result<Option<RecoveryReport>, BackupError> {
        read_recovery_report(&self.paths)
    }

    pub fn acknowledge_recovery(&self) -> Result<(), BackupError> {
        let _guard = self.lock_operation()?;
        acknowledge_recovery_report(&self.paths)
    }

    fn recover_pending_locked(&self) -> Result<Option<RecoveryReport>, BackupError> {
        let Some(mut journal) = read_journal(&self.paths)? else {
            return Ok(None);
        };

        if journal.stage == OperationStage::Committed {
            // A post-history failure is deliberately non-fatal. Retry it quietly.
            if journal.post_backup_id.is_none() {
                let _ = self.ensure_post_record_locked(&mut journal);
            }
            return Ok(None);
        }
        if journal.stage == OperationStage::RolledBack {
            return Ok(None);
        }

        let actual = self.registry.read_raw().ok();
        let current_guid = actual.as_ref().and_then(|value| value.as_guid());
        let (status, message, backup_id) = if actual.as_ref() == Some(&journal.original) {
            journal.stage = OperationStage::RolledBack;
            (
                TransactionStatus::RolledBack,
                "启动恢复：检测到原值仍在，操作未生效或已回滚。".to_string(),
                journal.pre_backup_id.clone(),
            )
        } else if actual.as_ref() == Some(&journal.target) {
            journal.stage = OperationStage::Committed;
            (
                TransactionStatus::Committed,
                "启动恢复：检测到目标值已写入，已补记提交状态。".to_string(),
                journal.pre_backup_id.clone(),
            )
        } else {
            journal.stage = OperationStage::Inconsistent;
            (
                TransactionStatus::Inconsistent,
                "启动恢复：当前值既不是原值也不是目标值，已锁定写入，请人工确认恢复。".to_string(),
                journal.pre_backup_id.clone(),
            )
        };
        journal.updated_at = now_millis();
        journal.message = Some(message.clone());
        let _ = write_journal(&self.paths, &journal);
        if status == TransactionStatus::Committed && journal.post_backup_id.is_none() {
            let _ = self.ensure_post_record_locked(&mut journal);
        }

        let report = RecoveryReport {
            operation_id: journal.operation_id.clone(),
            kind: journal.kind,
            status,
            was_interrupted: true,
            original_guid: journal.original_guid.clone(),
            target_guid: journal.target_guid.clone(),
            current_guid,
            current_raw_data_hex: actual.as_ref().map(|value| value.raw_data_hex.clone()),
            backup_id,
            message,
            reported_at: now_millis(),
        };
        let _ = write_recovery_report(&self.paths, &report);
        Ok(Some(report))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use tempfile::TempDir;

    use crate::model::{
        encode_reg_sz, from_hex, is_canonical_guid, sha256_hex, to_hex, OperationKind, REG_SZ_TYPE,
    };
    use crate::registry::fake::{FakeRegistry, FakeWrite};
    use crate::storage::{
        atomic_write, migrate_legacy_backups, read_journal, write_journal, BackupStore,
    };

    const A: &str = "550e8400-e29b-41d4-a716-446655440000";
    const A_UPPER: &str = "550E8400-E29B-41D4-A716-446655440000";
    const B: &str = "12345678-1234-4234-8234-123456789012";
    const C: &str = "11111111-2222-4333-8444-555555555555";

    fn setup(initial: Option<&str>) -> (TempDir, MachineIdService, Arc<FakeRegistry>) {
        let dir = TempDir::new().unwrap();
        let registry = Arc::new(FakeRegistry::new(initial));
        let service = MachineIdService::new(
            registry.clone(),
            DataPaths::at(dir.path().join("data")),
            IntegrityKey::test_key(),
        );
        (dir, service, registry)
    }

    fn pending_journal(
        service: &MachineIdService,
        stage: OperationStage,
        original: &RawRegistryValue,
        target: &str,
    ) {
        let journal = OperationJournal {
            schema_version: 1,
            operation_id: "op_recovery_test".into(),
            kind: OperationKind::Replace,
            stage,
            original: original.clone(),
            target: RawRegistryValue::from_guid(target),
            original_guid: A_UPPER.into(),
            target_guid: target.to_ascii_uppercase(),
            pre_backup_id: "pre_recovery_test".into(),
            post_backup_id: None,
            created_at: now_millis(),
            updated_at: now_millis(),
            message: None,
        };
        write_journal(&service.paths, &journal).unwrap();
    }

    #[test]
    fn generated_guid_is_uuid_v4_and_target_validation_is_strict() {
        let guid = generate_random_guid().unwrap();
        assert!(is_canonical_guid(&guid));
        assert_eq!(&guid[14..15], "4");
        assert!(matches!(&guid[19..20], "8" | "9" | "A" | "B"));
        assert!(validate_new_target(&guid).is_ok());
        assert!(matches!(
            validate_new_target("00000000-0000-0000-0000-000000000000"),
            Err(BackupError::InvalidGuidFormat(_))
        ));
        assert!(matches!(
            validate_new_target("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"),
            Err(BackupError::InvalidGuidFormat(_))
        ));
        assert!(matches!(
            validate_new_target("not-a-guid"),
            Err(BackupError::InvalidGuidFormat(_))
        ));
    }

    #[test]
    fn raw_snapshot_round_trips_exact_bytes_case_and_type() {
        let raw = RawRegistryValue::from_guid(A);
        let record =
            BackupRecord::new("rec".into(), "op".into(), &raw, BackupReason::Manual).unwrap();
        record.verify().unwrap();
        assert_eq!(record.guid, A_UPPER);
        assert_eq!(record.raw_value().unwrap(), raw);
        assert_eq!(record.value_type, REG_SZ_TYPE);
        assert_eq!(from_hex(&record.raw_data_hex).unwrap(), encode_reg_sz(A));
    }

    #[test]
    fn manual_backup_is_durable_and_updating_note_does_not_change_checksum() {
        let (_dir, service, _registry) = setup(Some(A));
        let item = service.create_manual_backup(Some("第一份".into())).unwrap();
        assert!(item.valid && item.restorable && item.equals_current);
        let original_hash = item.record.sha256.clone();
        let updated = service
            .update_backup_description(&item.record.id, Some("修改后的备注".into()))
            .unwrap();
        assert_eq!(updated.description.as_deref(), Some("修改后的备注"));
        assert_eq!(updated.record.sha256, original_hash);
        let listed = service.list_backups().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].description.as_deref(), Some("修改后的备注"));
    }

    #[test]
    fn replace_commits_only_after_readback_and_records_both_sides() {
        let (_dir, service, registry) = setup(Some(A));
        let outcome = service
            .write_machine_guid(B, Some("测试替换".into()))
            .unwrap();
        assert_eq!(outcome.status, TransactionStatus::Committed);
        assert!(outcome.success);
        assert_eq!(outcome.previous_guid, A_UPPER);
        assert_eq!(outcome.new_guid, B);
        assert_eq!(outcome.current_guid.as_deref(), Some(B));
        assert_eq!(outcome.pre_backup.as_ref().unwrap().record.guid, A_UPPER);
        assert_eq!(outcome.post_backup.as_ref().unwrap().record.guid, B);
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(B)));
        let journal = read_journal(&service.paths).unwrap().unwrap();
        assert_eq!(journal.stage, OperationStage::Committed);
        assert!(journal.post_backup_id.is_some());
        assert_eq!(service.list_backups().unwrap().len(), 2);
    }

    #[test]
    fn write_always_creates_a_fresh_preimage_even_when_guid_was_backed_up() {
        let (_dir, service, _registry) = setup(Some(A));
        service.create_manual_backup(None).unwrap();
        service.create_manual_backup(None).unwrap();
        let outcome = service.write_machine_guid(B, None).unwrap();
        assert!(outcome.success);
        let listed = service.list_backups().unwrap();
        let preimage = outcome.pre_backup.as_ref().unwrap();
        assert_eq!(
            listed
                .iter()
                .filter(|item| item.record.reason == BackupReason::PreReplace)
                .count(),
            1
        );
        assert!(listed
            .iter()
            .any(|item| item.record.id == preimage.record.id));
        assert_eq!(listed.len(), 4);
    }

    #[test]
    fn backup_storage_failure_never_reaches_registry() {
        let (_dir, service, registry) = setup(Some(A));
        service.paths.ensure().unwrap();
        fs::create_dir(service.paths.backups()).unwrap();
        let result = service.write_machine_guid(B, None);
        assert!(matches!(result, Err(BackupError::StorageError(_))));
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(A)));
    }

    #[test]
    fn non_admin_is_rejected_before_any_snapshot_or_write() {
        let (_dir, service, registry) = setup(Some(A));
        registry.set_writable(false);
        let result = service.write_machine_guid(B, None);
        assert!(matches!(result, Err(BackupError::InsufficientPermissions)));
        assert!(service.list_backups().unwrap().is_empty());
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(A)));
    }

    #[test]
    fn source_change_before_write_aborts_without_overwriting() {
        let (_dir, service, registry) = setup(Some(A));
        registry.change_after_reads(2, C);
        let result = service.write_machine_guid(B, None);
        assert!(matches!(result, Err(BackupError::SourceChanged)));
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(C)));
    }

    #[test]
    fn write_error_with_unchanged_original_reports_rolled_back() {
        let (_dir, service, registry) = setup(Some(A));
        registry.script([FakeWrite::Error]);
        let outcome = service.write_machine_guid(B, None).unwrap();
        assert_eq!(outcome.status, TransactionStatus::RolledBack);
        assert!(!outcome.success);
        assert_eq!(outcome.current_guid.as_deref(), Some(A_UPPER));
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(A)));
        assert_eq!(
            read_journal(&service.paths).unwrap().unwrap().stage,
            OperationStage::RolledBack
        );
    }

    #[test]
    fn readback_mismatch_rolls_back_to_exact_original_bytes() {
        let (_dir, service, registry) = setup(Some(A));
        registry.script([FakeWrite::Corrupt, FakeWrite::Apply]);
        let before = registry.current().unwrap();
        let outcome = service.write_machine_guid(B, None).unwrap();
        assert_eq!(outcome.status, TransactionStatus::RolledBack);
        assert!(!outcome.success);
        assert_eq!(registry.current(), Some(before));
        assert_eq!(outcome.current_guid.as_deref(), Some(A_UPPER));
        assert_eq!(
            read_journal(&service.paths).unwrap().unwrap().stage,
            OperationStage::RolledBack
        );
    }

    #[test]
    fn rollback_failure_is_exposed_as_inconsistent_and_locks_new_writes() {
        let (_dir, service, registry) = setup(Some(A));
        registry.script([FakeWrite::Corrupt, FakeWrite::Error]);
        let outcome = service.write_machine_guid(B, None).unwrap();
        assert_eq!(outcome.status, TransactionStatus::Inconsistent);
        assert!(!outcome.success);
        let current = registry.current().unwrap();
        assert_ne!(current, RawRegistryValue::from_guid(A));
        assert_ne!(current, RawRegistryValue::from_guid(B));
        assert!(outcome.current_guid.is_some());
        assert_eq!(
            read_journal(&service.paths).unwrap().unwrap().stage,
            OperationStage::Inconsistent
        );
        let blocked = service.write_machine_guid(B, None);
        assert!(matches!(blocked, Err(BackupError::PendingRecovery(_))));
        assert_eq!(registry.current(), Some(current));
    }

    #[test]
    fn posthistory_failure_does_not_turn_committed_write_into_failure() {
        let dir = TempDir::new().unwrap();
        let fake = Arc::new(FakeRegistry::new(Some(A)));
        let backups_path = dir.path().join("data").join("backups.json");
        let registry: Arc<dyn RegistryBackend> = Arc::new(PostFailingRegistry {
            inner: fake.clone(),
            backups_path: backups_path.clone(),
        });
        let service = MachineIdService::new(
            registry,
            DataPaths::at(dir.path().join("data")),
            IntegrityKey::test_key(),
        );
        let outcome = service.write_machine_guid(B, None).unwrap();
        assert!(outcome.success);
        assert_eq!(outcome.status, TransactionStatus::Committed);
        assert!(outcome.post_backup.is_none());
        assert!(outcome
            .warnings
            .iter()
            .any(|warning| warning.contains("历史记录")));
        assert_eq!(fake.current(), Some(RawRegistryValue::from_guid(B)));
        assert!(backups_path.is_dir());
    }

    struct PostFailingRegistry {
        inner: Arc<FakeRegistry>,
        backups_path: std::path::PathBuf,
    }

    impl RegistryBackend for PostFailingRegistry {
        fn read_raw(&self) -> Result<RawRegistryValue, BackupError> {
            self.inner.read_raw()
        }

        fn check_write_access(&self) -> Result<(), BackupError> {
            self.inner.check_write_access()
        }

        fn write_raw(&self, value: &RawRegistryValue) -> Result<(), BackupError> {
            self.inner.write_raw(value)?;
            if self.backups_path.exists() {
                fs::remove_file(&self.backups_path)
                    .map_err(|error| BackupError::StorageError(error.to_string()))?;
            }
            fs::create_dir(&self.backups_path)
                .map_err(|error| BackupError::StorageError(error.to_string()))?;
            Ok(())
        }
    }

    #[test]
    fn backend_preview_is_single_use_and_target_is_exact_preview() {
        let (_dir, service, registry) = setup(Some(A));
        let preview = service.preview_random_guid().unwrap();
        assert!(is_canonical_guid(&preview.guid));
        assert_eq!(&preview.guid[14..15], "4");
        let outcome = service
            .generate_from_preview(&preview.preview_id, Some("随机生成".into()))
            .unwrap();
        assert!(outcome.success);
        assert_eq!(outcome.new_guid, preview.guid);
        assert_eq!(
            registry.current(),
            Some(RawRegistryValue::from_guid(&preview.guid))
        );
        let reused = service.generate_from_preview(&preview.preview_id, None);
        assert!(matches!(reused, Err(BackupError::PreviewNotFound)));
    }

    #[test]
    fn expired_preview_is_rejected() {
        let (_dir, service, _registry) = setup(Some(A));
        let preview = service.preview_random_guid().unwrap();
        service
            .pending_preview
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .expires_at = 0;
        let result = service.generate_from_preview(&preview.preview_id, None);
        assert!(matches!(result, Err(BackupError::PreviewExpired)));
    }

    #[test]
    fn restore_round_trip_restores_exact_raw_bytes_and_snapshots_current_value() {
        let (_dir, service, registry) = setup(Some(A));
        let original_raw = registry.current().unwrap();
        let backup_id = service.create_manual_backup(None).unwrap().record.id;
        let write = service.write_machine_guid(B, None).unwrap();
        assert!(write.success);
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(B)));
        let restored = service.restore_backup(&backup_id).unwrap();
        assert!(restored.success);
        assert_eq!(restored.status, TransactionStatus::Committed);
        assert_eq!(restored.new_guid, A_UPPER);
        assert_eq!(registry.current(), Some(original_raw));
        assert_eq!(restored.pre_backup.as_ref().unwrap().record.guid, B);
        assert_eq!(restored.post_backup.as_ref().unwrap().record.guid, A_UPPER);
    }

    #[test]
    fn tampered_backup_is_rejected_without_registry_write() {
        let (_dir, service, registry) = setup(Some(A));
        let id = service.create_manual_backup(None).unwrap().record.id;
        let mut store = BackupStore::load(&service.paths).unwrap();
        let record = store.find_mut(&id).unwrap();
        record.raw_data_hex.push_str("00");
        store.save(&service.paths).unwrap();
        let result = service.restore_backup(&id);
        assert!(matches!(result, Err(BackupError::InvalidBackup(_))));
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(A)));
    }

    #[test]
    fn export_import_roundtrip_and_tampered_bundle_rejection() {
        let (dir, service, _registry) = setup(Some(A));
        service
            .create_manual_backup(Some("导出备注".into()))
            .unwrap();
        let export_path = dir.path().join("bundle.json");
        let exported = service.export_backups(&export_path).unwrap();
        assert_eq!(exported.count, 1);
        let imported = service.import_backups(&export_path).unwrap();
        assert_eq!(imported.imported, 0);
        assert_eq!(imported.skipped, 1);

        let (_other_dir, other, _) = setup(Some(C));
        let imported_other = other.import_backups(&export_path).unwrap();
        assert_eq!(imported_other.imported, 1);
        let notes = BackupStore::load(&other.paths).unwrap();
        assert_eq!(
            notes.notes.values().next().map(String::as_str),
            Some("导出备注")
        );

        let raw = fs::read_to_string(&export_path).unwrap();
        let tampered = raw.replacen("\"valueType\": 1", "\"valueType\": 3", 1);
        let tampered_path = dir.path().join("tampered.json");
        fs::write(&tampered_path, tampered).unwrap();
        let (_clean_dir, clean, _) = setup(Some(B));
        assert!(matches!(
            clean.import_backups(&tampered_path),
            Err(BackupError::InvalidBackup(_))
        ));
    }

    #[test]
    fn last_safety_backup_requires_explicit_confirmation() {
        let (_dir, service, _registry) = setup(Some(A));
        let id = service.create_manual_backup(None).unwrap().record.id;
        assert!(matches!(
            service.delete_backup(&id, false),
            Err(BackupError::LastSafetyBackup)
        ));
        assert_eq!(service.list_backups().unwrap().len(), 1);
        service.delete_backup(&id, true).unwrap();
        assert!(service.list_backups().unwrap().is_empty());
        service.create_manual_backup(None).unwrap();
        assert!(matches!(
            service.clear_all_backups(false),
            Err(BackupError::LastSafetyBackup)
        ));
        service.clear_all_backups(true).unwrap();
        assert!(service.list_backups().unwrap().is_empty());
    }

    #[test]
    fn atomic_save_keeps_previous_generation_as_bak() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("state.json");
        atomic_write(&path, br#"{"generation":1}"#).unwrap();
        atomic_write(&path, br#"{"generation":2}"#).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"generation":2}"#);
        assert_eq!(
            fs::read_to_string(path.with_file_name("state.json.bak")).unwrap(),
            r#"{"generation":1}"#
        );
    }

    #[test]
    fn legacy_backup_store_is_imported_without_losing_note_or_timestamp() {
        let dir = TempDir::new().unwrap();
        let legacy = dir.path().join("legacy.json");
        fs::write(
            &legacy,
            format!(
                r#"{{"backups":[{{"id":"backup_1700000000000","guid":"{}","source":"HKLM\\SOFTWARE\\Microsoft\\Cryptography","timestamp":1700000000,"description":"旧版备份"}},{{"id":"bad","guid":"not-a-guid","source":"x","timestamp":1}}]}}"#,
                A
            ),
        )
        .unwrap();
        let paths = DataPaths::at(dir.path().join("new-data"));
        let key = IntegrityKey::test_key();
        assert_eq!(migrate_legacy_backups(&legacy, &paths, &key).unwrap(), 1);
        let store = BackupStore::load(&paths).unwrap();
        assert_eq!(store.backups.len(), 1);
        let record = &store.backups[0];
        key.verify_record(record).unwrap();
        assert_eq!(record.timestamp, 1_700_000_000);
        assert_eq!(record.raw_value().unwrap(), RawRegistryValue::from_guid(A));
        assert_eq!(
            store.notes.get(&record.id).map(String::as_str),
            Some("旧版备份")
        );
        assert_eq!(migrate_legacy_backups(&legacy, &paths, &key).unwrap(), 0);
        assert_eq!(BackupStore::load(&paths).unwrap().backups.len(), 1);
    }

    #[test]
    fn missing_or_nonstandard_original_is_rejected_without_snapshot() {
        let (_dir, service, registry) = setup(None);
        assert!(matches!(
            service.write_machine_guid(B, None),
            Err(BackupError::NotFound)
        ));
        let raw = RawRegistryValue {
            value_type: 4,
            raw_data_hex: to_hex(&[1, 0, 0, 0]),
        };
        registry.set_raw(raw);
        assert!(matches!(
            service.write_machine_guid(B, None),
            Err(BackupError::UnsupportedOriginal(_))
        ));
        assert!(service.list_backups().unwrap().is_empty());
    }

    #[test]
    fn preview_candidate_never_equals_current_and_is_uuid_v4() {
        let (_dir, service, _registry) = setup(Some(A));
        for _ in 0..20 {
            let preview = service.preview_random_guid().unwrap();
            assert_ne!(preview.guid, A_UPPER);
            assert!(is_canonical_guid(&preview.guid));
            assert_eq!(&preview.guid[14..15], "4");
            assert!(matches!(&preview.guid[19..20], "8" | "9" | "A" | "B"));
        }
    }

    #[test]
    fn recovery_with_original_current_resolves_to_rolled_back() {
        let (_dir, service, _registry) = setup(Some(A));
        let original = RawRegistryValue::from_guid(A);
        pending_journal(&service, OperationStage::WriteAttempted, &original, B);
        let report = service.recover_pending().unwrap().unwrap();
        assert_eq!(report.status, TransactionStatus::RolledBack);
        assert_eq!(report.current_guid.as_deref(), Some(A_UPPER));
        assert_eq!(
            read_journal(&service.paths).unwrap().unwrap().stage,
            OperationStage::RolledBack
        );
        assert!(service.recover_pending().unwrap().is_none());
    }

    #[test]
    fn recovery_with_target_current_resolves_committed_and_repairs_history() {
        let (_dir, service, registry) = setup(Some(B));
        let original = RawRegistryValue::from_guid(A);
        pending_journal(&service, OperationStage::WriteAttempted, &original, B);
        let report = service.recover_pending().unwrap().unwrap();
        assert_eq!(report.status, TransactionStatus::Committed);
        let journal = read_journal(&service.paths).unwrap().unwrap();
        assert_eq!(journal.stage, OperationStage::Committed);
        assert!(journal.post_backup_id.is_some());
        let listed = service.list_backups().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].record.guid, B);
        assert!(listed[0].equals_current);
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(B)));
    }

    #[test]
    fn recovery_with_unknown_current_is_inconsistent_and_blocks_writes() {
        let (_dir, service, registry) = setup(Some(C));
        let original = RawRegistryValue::from_guid(A);
        pending_journal(&service, OperationStage::WriteAttempted, &original, B);
        let report = service.recover_pending().unwrap().unwrap();
        assert_eq!(report.status, TransactionStatus::Inconsistent);
        assert_eq!(report.current_guid.as_deref(), Some(C));
        assert_eq!(
            read_journal(&service.paths).unwrap().unwrap().stage,
            OperationStage::Inconsistent
        );
        assert!(matches!(
            service.write_machine_guid(C, None),
            Err(BackupError::PendingRecovery(_))
        ));
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(C)));
    }

    #[test]
    fn recovery_report_is_persisted_and_acknowledged() {
        let (_dir, service, _registry) = setup(Some(A));
        let original = RawRegistryValue::from_guid(A);
        pending_journal(&service, OperationStage::Prepared, &original, B);
        service.recover_pending().unwrap();
        assert!(service.read_recovery_report().unwrap().is_some());
        service.acknowledge_recovery().unwrap();
        assert!(service.read_recovery_report().unwrap().is_none());
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_second_operation_handle_is_rejected_while_lock_is_held() {
        let (_dir, service, registry) = setup(Some(A));
        let _guard = service.lock_operation().unwrap();
        let second = MachineIdService::new(
            registry.clone(),
            DataPaths::at(service.paths.root.clone()),
            IntegrityKey::test_key(),
        );
        let result = second.create_manual_backup(None);
        assert!(matches!(result, Err(BackupError::OperationBusy)));
        assert!(service.list_backups().unwrap().is_empty());
    }
}

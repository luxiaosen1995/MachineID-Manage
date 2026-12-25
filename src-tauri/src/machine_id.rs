use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use crate::integrity::IntegrityKey;
pub use crate::model::BackupError;
use crate::model::{
    canonical_guid, generate_random_guid, now_millis, sha256_hex, validate_new_target,
    BackupListItem, BackupReason, BackupRecord, OperationJournal, OperationKind, OperationStage,
    PendingPreview, RawRegistryValue, RecoveryReport, TransactionOutcome, TransactionStatus,
    REG_SZ_TYPE,
};
use crate::registry::{default_registry, RegistryBackend};
use crate::storage::{
    acknowledge_recovery_report, atomic_write_json, export_bundle, import_bundle, read_journal,
    read_recovery_report, write_journal, write_recovery_report, BackupStore, DataPaths,
    ExportResult, ImportResult,
};
use fs2::FileExt;

const PREVIEW_TTL_MS: u64 = 5 * 60 * 1000;

type ElevateFn = dyn Fn(
        &MachineIdService,
        OperationKind,
        Option<String>,
        Option<String>,
        Option<String>,
    ) -> Result<TransactionOutcome, BackupError>
    + Send
    + Sync;

// 初始化失败不写入 OnceLock，后续调用可重试；互斥锁避免并发重复初始化。
static GLOBAL_SERVICE: OnceLock<MachineIdService> = OnceLock::new();
static GLOBAL_SERVICE_INIT_LOCK: Mutex<()> = Mutex::new(());

fn get_or_init_service<'a, T>(
    cell: &'a OnceLock<T>,
    init_lock: &Mutex<()>,
    init: impl FnOnce() -> Result<T, BackupError>,
) -> Result<&'a T, BackupError> {
    if let Some(value) = cell.get() {
        return Ok(value);
    }
    let _init_guard = init_lock.lock().map_err(|_| BackupError::OperationBusy)?;
    if let Some(value) = cell.get() {
        return Ok(value);
    }
    let created = init()?;
    let _ = cell.set(created);
    cell.get()
        .ok_or_else(|| BackupError::StorageError("全局服务初始化异常".into()))
}

pub fn service() -> Result<&'static MachineIdService, BackupError> {
    get_or_init_service(
        &GLOBAL_SERVICE,
        &GLOBAL_SERVICE_INIT_LOCK,
        MachineIdService::new_default,
    )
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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RescueSnapshot {
    pub value_type: u32,
    pub raw_data_hex: String,
    pub sha256: String,
    pub captured_at: u64,
}

pub struct MachineIdService {
    registry: Arc<dyn RegistryBackend>,
    paths: DataPaths,
    integrity: IntegrityKey,
    allow_elevation: bool,
    operation_lock: Mutex<()>,
    pending_preview: Mutex<Option<PendingPreview>>,
    elevate_fn: Arc<ElevateFn>,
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
            elevate_fn: Arc::new(crate::helper::run_elevated_operation),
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

    fn item_for(
        &self,
        record: &BackupRecord,
        store: &BackupStore,
        current_raw: Option<&RawRegistryValue>,
    ) -> BackupListItem {
        let note = store.notes.get(&record.id).cloned();
        let operation_note = store.operation_notes.get(&record.operation_id).cloned();
        let aborted = store.aborted_operations.contains(&record.operation_id);
        let verification = self.integrity.verify_record(record);
        let valid = verification.is_ok();
        let equals_current = valid
            && current_raw
                .map(|cur| {
                    record.value_type == cur.value_type
                        && record.raw_data_hex.eq_ignore_ascii_case(&cur.raw_data_hex)
                })
                .unwrap_or(false);
        BackupListItem {
            record: record.clone(),
            description: note,
            valid,
            error: verification.err().map(|error| error.to_string()),
            restorable: valid,
            equals_current,
            operation_note,
            aborted,
        }
    }

    fn append_record_locked(
        &self,
        record: &BackupRecord,
        description: Option<&str>,
        current_raw: Option<&RawRegistryValue>,
    ) -> Result<BackupListItem, BackupError> {
        self.integrity.verify_record(record)?;
        let mut store = BackupStore::load(&self.paths)?;
        if let Some(existing) = store.find(&record.id) {
            if existing == record {
                return Ok(self.item_for(existing, &store, current_raw));
            }
            return Err(BackupError::ImportConflict(format!(
                "记录 ID 冲突且内容不同: {}",
                record.id
            )));
        }
        store.backups.push(record.clone());
        if let Some(text) = clean_note(description) {
            store.notes.insert(record.id.clone(), text.clone());
            store
                .operation_notes
                .insert(record.operation_id.clone(), text);
        }
        store.save(&self.paths)?;
        // 复用已校验并刚落盘的内存 store，不再重复读盘重载。
        self.integrity.verify_record(record)?;
        Ok(self.item_for(record, &store, current_raw))
    }

    fn mark_operation_aborted(&self, operation_id: &str) -> Result<(), BackupError> {
        let mut store = BackupStore::load(&self.paths)?;
        store.aborted_operations.insert(operation_id.to_string());
        store.save(&self.paths)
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

    fn peek_preview(&self, preview_id: &str) -> Result<PendingPreview, BackupError> {
        let pending = self
            .pending_preview
            .lock()
            .map_err(|_| BackupError::OperationBusy)?;
        let Some(current) = pending.as_ref() else {
            return Err(BackupError::PreviewNotFound);
        };
        if current.preview_id != preview_id {
            return Err(BackupError::PreviewNotFound);
        }
        if now_millis() >= current.expires_at {
            return Err(BackupError::PreviewExpired);
        }
        Ok(current.clone())
    }

    fn commit_preview(&self, preview_id: &str) -> Result<(), BackupError> {
        let mut pending = self
            .pending_preview
            .lock()
            .map_err(|_| BackupError::OperationBusy)?;
        if pending.as_ref().map(|preview| preview.preview_id.as_str()) == Some(preview_id) {
            pending.take();
        }
        Ok(())
    }

    fn run_elevated(
        &self,
        kind: OperationKind,
        target_guid: Option<String>,
        backup_id: Option<String>,
        description: Option<String>,
    ) -> Result<TransactionOutcome, BackupError> {
        (self.elevate_fn)(self, kind, target_guid, backup_id, description)
    }

    /// UAC/权限检查前的轻量预检：拒绝未解决 Inconsistent 锁与非标准/相同原始目标。
    fn preflight_target_value(&self, target: &RawRegistryValue) -> Result<(), BackupError> {
        self.ensure_no_pending_inconsistent()?;
        let target_guid = target
            .as_guid()
            .ok_or_else(|| BackupError::InvalidGuidFormat("目标值不是标准 REG_SZ GUID".into()))?;
        validate_new_target(&target_guid)?;
        let original = self.registry.read_raw()?;
        original
            .as_guid()
            .ok_or_else(|| BackupError::UnsupportedOriginal("当前值不是标准 REG_SZ GUID".into()))?;
        if original.same_raw(target) {
            return Err(BackupError::TargetSameAsCurrent);
        }
        Ok(())
    }

    fn preflight_restore(&self, id: &str) -> Result<(), BackupError> {
        self.ensure_no_pending_inconsistent()?;
        let store = BackupStore::load(&self.paths)?;
        let record = store
            .find(id)
            .ok_or_else(|| BackupError::BackupNotFound(id.to_string()))?;
        self.integrity.verify_record(record)?;
        let target = record.raw_value()?;
        validate_new_target(&record.guid)?;
        let original = self.registry.read_raw()?;
        original
            .as_guid()
            .ok_or_else(|| BackupError::UnsupportedOriginal("当前值不是标准 REG_SZ GUID".into()))?;
        if original.same_raw(&target) {
            return Err(BackupError::TargetSameAsCurrent);
        }
        Ok(())
    }

    fn ensure_no_pending_inconsistent(&self) -> Result<(), BackupError> {
        if let Some(journal) = read_journal(&self.paths)? {
            match journal.stage {
                OperationStage::Committed | OperationStage::RolledBack => return Ok(()),
                OperationStage::Inconsistent => {
                    return Err(BackupError::PendingRecovery(
                        journal
                            .message
                            .unwrap_or_else(|| "存在未解决的不一致操作".into()),
                    ));
                }
                _ => {
                    if let Some(report) = self.recover_pending()? {
                        if report.status == TransactionStatus::Inconsistent {
                            return Err(BackupError::PendingRecovery(report.message));
                        }
                        return Ok(());
                    }
                }
            }
        }
        if let Some(report) = read_recovery_report(&self.paths)? {
            if report.status == TransactionStatus::Inconsistent {
                return Err(BackupError::PendingRecovery(report.message));
            }
        }
        Ok(())
    }

    pub fn generate_from_preview(
        &self,
        preview_id: &str,
        description: Option<String>,
    ) -> Result<TransactionOutcome, BackupError> {
        let preview = self.peek_preview(preview_id)?;
        let target_normalized = validate_new_target(&preview.guid)?;
        let target = RawRegistryValue::from_guid(&target_normalized);
        self.preflight_target_value(&target)?;
        match self.registry.check_write_access() {
            Ok(()) => {}
            Err(BackupError::InsufficientPermissions) if self.allow_elevation => {
                let outcome = self.run_elevated(
                    OperationKind::Generate,
                    Some(target_normalized),
                    None,
                    description,
                )?;
                if outcome.status == TransactionStatus::Committed {
                    self.commit_preview(preview_id)?;
                }
                return Ok(outcome);
            }
            Err(error) => return Err(error),
        }
        let guard = self.lock_operation()?;
        let outcome = self.execute_transaction_locked(
            OperationKind::Generate,
            target,
            target_normalized,
            description,
            &guard,
        )?;
        if outcome.status == TransactionStatus::Committed {
            self.commit_preview(preview_id)?;
        }
        Ok(outcome)
    }

    pub fn create_manual_backup(
        &self,
        description: Option<String>,
    ) -> Result<BackupListItem, BackupError> {
        let _guard = self.lock_operation()?;
        let value = self.registry.read_raw()?;
        if value.as_guid().is_none() {
            return Err(BackupError::UnsupportedOriginal(
                "当前值不是标准 REG_SZ GUID".into(),
            ));
        }
        let operation_id = Self::new_id("manual")?;
        let record = BackupRecord::new(
            format!("{}_pre", operation_id),
            operation_id,
            &value,
            BackupReason::Manual,
        )?;
        let record = self.integrity.sign_record(record)?;
        self.append_record_locked(&record, description.as_deref(), Some(&value))
    }

    pub fn list_backups(&self) -> Result<Vec<BackupListItem>, BackupError> {
        let store = BackupStore::load(&self.paths)?;
        let current_raw = self.registry.read_raw().ok();
        let mut items: Vec<BackupListItem> = store
            .backups
            .iter()
            .map(|record| self.item_for(record, &store, current_raw.as_ref()))
            .collect();
        items.sort_by(|a, b| {
            b.record
                .timestamp
                .cmp(&a.record.timestamp)
                .then_with(|| b.record.id.cmp(&a.record.id))
        });
        Ok(items)
    }

    pub fn update_backup_description(
        &self,
        id: &str,
        description: Option<String>,
    ) -> Result<BackupListItem, BackupError> {
        let _guard = self.lock_operation()?;
        let mut store = BackupStore::load(&self.paths)?;
        let record = store
            .find(id)
            .cloned()
            .ok_or_else(|| BackupError::BackupNotFound(id.to_string()))?;
        let normalized = clean_note(description.as_deref());
        match &normalized {
            Some(text) => {
                store.notes.insert(id.to_string(), text.clone());
                store
                    .operation_notes
                    .insert(record.operation_id.clone(), text.clone());
            }
            None => {
                store.notes.remove(id);
            }
        }
        store.save(&self.paths)?;
        let current_raw = self.registry.read_raw().ok();
        Ok(self.item_for(&record, &store, current_raw.as_ref()))
    }

    pub fn delete_backup(&self, id: &str, confirm_last: bool) -> Result<(), BackupError> {
        let _guard = self.lock_operation()?;
        let mut store = BackupStore::load(&self.paths)?;
        let index = store
            .backups
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| BackupError::BackupNotFound(id.to_string()))?;
        let current_raw = self.registry.read_raw().ok();
        let candidate = &store.backups[index];
        let candidate_is_current = self.integrity.verify_record(candidate).is_ok()
            && current_raw.as_ref().is_some_and(|cur| {
                candidate.value_type == cur.value_type
                    && candidate
                        .raw_data_hex
                        .eq_ignore_ascii_case(&cur.raw_data_hex)
            });
        let remaining_current = store.backups.iter().enumerate().any(|(idx, record)| {
            idx != index
                && self.integrity.verify_record(record).is_ok()
                && current_raw.as_ref().is_some_and(|cur| {
                    record.value_type == cur.value_type
                        && record.raw_data_hex.eq_ignore_ascii_case(&cur.raw_data_hex)
                })
        });
        if !confirm_last && candidate_is_current && !remaining_current {
            return Err(BackupError::LastSafetyBackup);
        }
        let operation_id = candidate.operation_id.clone();
        store.backups.remove(index);
        store.notes.remove(id);
        if !store.backups.iter().any(|r| r.operation_id == operation_id) {
            store.operation_notes.remove(&operation_id);
            store.aborted_operations.remove(&operation_id);
        }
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
        store.operation_notes.clear();
        store.aborted_operations.clear();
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
        let target = RawRegistryValue::from_guid(&target_normalized);
        self.preflight_target_value(&target)?;
        match self.registry.check_write_access() {
            Ok(()) => {}
            Err(BackupError::InsufficientPermissions) if self.allow_elevation => {
                return self.run_elevated(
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
            target,
            target_normalized,
            description,
            &guard,
        )
    }

    pub fn restore_backup(&self, id: &str) -> Result<TransactionOutcome, BackupError> {
        self.preflight_restore(id)?;
        match self.registry.check_write_access() {
            Ok(()) => {}
            Err(BackupError::InsufficientPermissions) if self.allow_elevation => {
                return self.run_elevated(OperationKind::Restore, None, Some(id.to_string()), None);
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
        if original.same_raw(&target) {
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
        let pre_item =
            self.append_record_locked(&pre_record, description.as_deref(), Some(&original))?;

        let current_before_write = self.registry.read_raw()?;
        if !current_before_write.same_raw(&original) {
            self.mark_operation_aborted(&operation_id)?;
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

        if actual.as_ref().is_some_and(|value| value.same_raw(&target)) {
            return self.finish_committed(
                &mut journal,
                original_normalized,
                Some(pre_item),
                write_error,
            );
        }
        if actual
            .as_ref()
            .is_some_and(|value| value.same_raw(&original))
        {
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
        if after_rollback
            .as_ref()
            .is_some_and(|value| value.same_raw(&original))
        {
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
        let current_guid = actual.as_ref().and_then(|value| value.as_guid());
        let report = RecoveryReport {
            operation_id: journal.operation_id.clone(),
            kind: journal.kind,
            status: TransactionStatus::Inconsistent,
            was_interrupted: false,
            original_guid: journal.original_guid.clone(),
            target_guid: journal.target_guid.clone(),
            current_guid: current_guid.clone(),
            current_raw_data_hex: actual.as_ref().map(|value| value.raw_data_hex.clone()),
            backup_id: journal.pre_backup_id.clone(),
            message: "回滚后仍无法确认原值，需要人工恢复".into(),
            reported_at: now_millis(),
        };
        let _ = write_recovery_report(&self.paths, &report);
        Ok(TransactionOutcome {
            success: false,
            status: TransactionStatus::Inconsistent,
            previous_guid: original_normalized,
            new_guid: current_guid.clone().unwrap_or_default(),
            current_guid,
            pre_backup: Some(self.item_for(&pre_record, &BackupStore::load(&self.paths)?, None)),
            post_backup: None,
            warnings: vec!["当前值不是预期的原值或目标值；请使用授权恢复入口处理".into()],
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
        original_label: String,
        pre_item: Option<BackupListItem>,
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
        // 事务已提交，清理任何旧的未解决恢复报告，防止报告复活。
        let _ = acknowledge_recovery_report(&self.paths);
        let new_guid = journal.target_guid.clone();
        Ok(TransactionOutcome {
            success: true,
            status: TransactionStatus::Committed,
            previous_guid: original_label,
            new_guid: new_guid.clone(),
            current_guid: Some(new_guid),
            pre_backup: pre_item,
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
            return Ok(Some(self.item_for(existing, &store, Some(&journal.target))));
        }
        let note = store.operation_notes.get(&journal.operation_id).cloned();
        let record = BackupRecord::new(
            id.clone(),
            journal.operation_id.clone(),
            &journal.target,
            journal.kind.post_reason(),
        )?;
        let record = self.integrity.sign_record(record)?;
        let item = self.append_record_locked(&record, note.as_deref(), Some(&journal.target))?;
        journal.post_backup_id = Some(id);
        journal.updated_at = now_millis();
        write_journal(&self.paths, journal)?;
        Ok(Some(item))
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
        if let Some(journal) = read_journal(&self.paths)? {
            if !matches!(
                journal.stage,
                OperationStage::Committed | OperationStage::RolledBack
            ) {
                return Err(BackupError::PendingRecovery(
                    journal
                        .message
                        .unwrap_or_else(|| "操作日志尚未进入终态，不能清除恢复现场".into()),
                ));
            }
        }
        if let Some(report) = read_recovery_report(&self.paths)? {
            if report.status == TransactionStatus::Inconsistent {
                return Err(BackupError::PendingRecovery(
                    "不一致状态尚未恢复，不能删除恢复报告".into(),
                ));
            }
        }
        acknowledge_recovery_report(&self.paths)
    }

    fn recover_pending_locked(&self) -> Result<Option<RecoveryReport>, BackupError> {
        let Some(mut journal) = read_journal(&self.paths)? else {
            return Ok(None);
        };

        if journal.stage == OperationStage::Committed {
            if journal.post_backup_id.is_none() {
                let _ = self.ensure_post_record_locked(&mut journal);
            }
            self.remove_stale_inconsistent_report();
            return Ok(None);
        }
        if journal.stage == OperationStage::RolledBack {
            self.remove_stale_inconsistent_report();
            return Ok(None);
        }

        let actual = self.registry.read_raw().ok();
        let current_guid = actual.as_ref().and_then(|value| value.as_guid());
        let (status, message, backup_id) = if actual
            .as_ref()
            .is_some_and(|value| value.same_raw(&journal.original))
        {
            journal.stage = OperationStage::RolledBack;
            (
                TransactionStatus::RolledBack,
                "启动恢复：检测到原值仍在，操作未生效或已回滚。".to_string(),
                journal.pre_backup_id.clone(),
            )
        } else if actual
            .as_ref()
            .is_some_and(|value| value.same_raw(&journal.target))
        {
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

    fn remove_stale_inconsistent_report(&self) {
        if let Ok(Some(report)) = read_recovery_report(&self.paths) {
            if report.status == TransactionStatus::Inconsistent {
                let _ = acknowledge_recovery_report(&self.paths);
            }
        }
    }

    /// 显式人工授权恢复：仅用于未解决 Inconsistent 日志，可恢复非标准当前原始值。
    pub fn recover_from_inconsistent(
        &self,
        backup_id: &str,
        expected_current_hex: Option<String>,
    ) -> Result<TransactionOutcome, BackupError> {
        let _guard = self.lock_operation()?;
        let mut existing_journal = match read_journal(&self.paths)? {
            Some(journal) => journal,
            None => {
                return Err(BackupError::PendingRecovery(
                    "当前没有操作日志，无需授权恢复".into(),
                ));
            }
        };
        if existing_journal.stage != OperationStage::Inconsistent {
            let _ = self.recover_pending_locked()?;
            existing_journal = read_journal(&self.paths)?.ok_or_else(|| {
                BackupError::PendingRecovery("当前没有需要人工恢复的操作日志".into())
            })?;
        }
        if existing_journal.stage != OperationStage::Inconsistent {
            return Err(BackupError::PendingRecovery(
                "当前日志不是未解决的 Inconsistent 状态，请使用普通恢复入口".into(),
            ));
        }
        let original_pre_backup_id = existing_journal.pre_backup_id.clone();

        let store = BackupStore::load(&self.paths)?;
        let target_record = store
            .find(backup_id)
            .ok_or_else(|| BackupError::BackupNotFound(backup_id.to_string()))?;
        self.integrity.verify_record(target_record)?;
        let target = target_record.raw_value()?;
        let target_normalized = canonical_guid(&target_record.guid)?;
        if target.value_type != REG_SZ_TYPE {
            return Err(BackupError::InvalidBackup(
                "恢复目标不是 REG_SZ 类型".into(),
            ));
        }

        let current = self.registry.read_raw().map_err(|error| match error {
            BackupError::NotFound => {
                BackupError::RegistryError("无法读取当前 MachineGuid 原始值，已拒绝救援写入".into())
            }
            other => other,
        })?;
        let raw_bytes = current.bytes()?;
        if let Some(expected) = expected_current_hex
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if !expected.eq_ignore_ascii_case(&current.raw_data_hex) {
                return Err(BackupError::SourceChanged);
            }
        }

        // 现场救援快照：兼容非标准 valueType / 非 UTF-16 字节，原子落盘并附 sha256。
        let rescue_dir = self.paths.rescue_snapshots();
        let mut rescue_path = PathBuf::new();
        for _ in 0..8 {
            let suffix: String = generate_random_guid()?
                .chars()
                .filter(|ch| ch.is_ascii_hexdigit())
                .take(10)
                .collect();
            let candidate = rescue_dir.join(format!("rescue-{}-{}.json", now_millis(), suffix));
            if !candidate.exists() {
                rescue_path = candidate;
                break;
            }
        }
        if rescue_path.as_os_str().is_empty() {
            return Err(BackupError::StorageError(
                "无法生成唯一的救援现场快照文件名".into(),
            ));
        }
        let snapshot = RescueSnapshot {
            value_type: current.value_type,
            raw_data_hex: current.raw_data_hex.clone(),
            sha256: sha256_hex(&raw_bytes),
            captured_at: now_millis(),
        };
        atomic_write_json(&rescue_path, &snapshot)?;

        let operation_id = Self::new_id("op")?;
        let current_guid = current.as_guid();
        let mut pre_item_opt = None;
        let pre_ref = if current_guid.is_some() {
            let pre_id = format!("{}_pre", operation_id);
            let pre_record = BackupRecord::new(
                pre_id.clone(),
                operation_id.clone(),
                &current,
                BackupReason::PreRestore,
            )?;
            let pre_record = self.integrity.sign_record(pre_record)?;
            pre_item_opt = Some(self.append_record_locked(
                &pre_record,
                Some("人工授权恢复写前快照"),
                Some(&current),
            )?);
            pre_id
        } else {
            format!(
                "rescue:{}",
                rescue_path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
        };

        // 锁内二次读源校验（TOCTOU）：快照后源值又变化则中止且不覆盖新值。
        let before_write = self.registry.read_raw()?;
        if !before_write.same_raw(&current) {
            if pre_item_opt.is_some() {
                self.mark_operation_aborted(&operation_id)?;
            }
            return Err(BackupError::SourceChanged);
        }
        self.registry.check_write_access()?;

        let mut journal = OperationJournal {
            schema_version: 1,
            operation_id,
            kind: OperationKind::Restore,
            stage: OperationStage::Prepared,
            original: current.clone(),
            target: target.clone(),
            original_guid: current_guid.clone().unwrap_or_default(),
            target_guid: target_normalized.clone(),
            pre_backup_id: pre_ref,
            post_backup_id: None,
            created_at: now_millis(),
            updated_at: now_millis(),
            message: Some("人工授权恢复：现场已救援落盘".into()),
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

        if actual.as_ref().is_some_and(|value| value.same_raw(&target)) {
            let outcome = self.finish_committed(
                &mut journal,
                current_guid
                    .clone()
                    .unwrap_or_else(|| "non-standard-raw".into()),
                pre_item_opt,
                write_error,
            )?;
            acknowledge_recovery_report(&self.paths)?;
            return Ok(outcome);
        }

        // 回滚目标是救援前的实际原始字节（支持非标准值）。
        let rollback_needed = !actual
            .as_ref()
            .is_some_and(|value| value.same_raw(&current));
        let rollback_error = if rollback_needed {
            self.registry
                .write_raw(&current)
                .err()
                .map(|e| e.to_string())
        } else {
            None
        };
        let after_rollback = self.registry.read_raw().ok();
        if after_rollback
            .as_ref()
            .is_some_and(|value| value.same_raw(&current))
        {
            journal.stage = OperationStage::RolledBack;
            journal.updated_at = now_millis();
            journal.message = Some("人工授权恢复未生效，已确认恢复到救援前原值".into());
            let journal_error = write_journal(&self.paths, &journal).err();
            let mut message = "恢复写入未生效，已回滚并确认原值未变".to_string();
            if let Some(error) = write_error {
                message = format!("{message}（写入错误: {error}）");
            }
            let mut warnings = Vec::new();
            if let Some(error) = journal_error {
                warnings.push(format!("操作日志写入失败: {error}"));
            }
            if let Some(error) = rollback_error {
                warnings.push(format!("回滚阶段报告错误: {error}"));
            }
            let store = BackupStore::load(&self.paths)?;
            let pre_backup_item = pre_item_opt.map(|item| {
                store
                    .find(&item.record.id)
                    .map(|rec| self.item_for(rec, &store, after_rollback.as_ref()))
                    .unwrap_or(item)
            });
            return Ok(TransactionOutcome {
                success: false,
                status: TransactionStatus::RolledBack,
                previous_guid: current_guid.clone().unwrap_or_default(),
                new_guid: current_guid.clone().unwrap_or_default(),
                current_guid,
                pre_backup: pre_backup_item,
                post_backup: None,
                warnings,
                message,
            });
        }

        journal.stage = OperationStage::Inconsistent;
        journal.updated_at = now_millis();
        journal.message = Some("授权恢复回滚失败，仍保持不一致锁定".into());
        let _ = write_journal(&self.paths, &journal);
        let actual_guid = after_rollback.as_ref().and_then(|value| value.as_guid());
        let report = RecoveryReport {
            operation_id: journal.operation_id.clone(),
            kind: journal.kind,
            status: TransactionStatus::Inconsistent,
            was_interrupted: false,
            original_guid: journal.original_guid.clone(),
            target_guid: journal.target_guid.clone(),
            current_guid: actual_guid.clone(),
            current_raw_data_hex: after_rollback
                .as_ref()
                .map(|value| value.raw_data_hex.clone()),
            backup_id: original_pre_backup_id,
            message: "授权恢复后仍无法确认机器码值，请核对救援快照后重试".into(),
            reported_at: now_millis(),
        };
        let _ = write_recovery_report(&self.paths, &report);
        let store = BackupStore::load(&self.paths)?;
        Ok(TransactionOutcome {
            success: false,
            status: TransactionStatus::Inconsistent,
            previous_guid: journal.original_guid.clone(),
            new_guid: actual_guid.clone().unwrap_or_default(),
            current_guid: actual_guid,
            pre_backup: pre_item_opt,
            post_backup: None,
            warnings: store
                .find(&journal.pre_backup_id)
                .map(|_| vec!["救援快照已保留，可重试授权恢复".into()])
                .unwrap_or_else(|| vec!["现场快照已保留在 rescue-snapshots 目录".into()]),
            message: report.message,
        })
    }
}

fn clean_note(description: Option<&str>) -> Option<String> {
    description
        .map(str::trim)
        .map(|text| text.chars().take(200).collect::<String>())
        .filter(|text| !text.is_empty())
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
        // 预检读取 #1、事务 original 读取 #2、写前二次确认 #3。
        registry.change_after_reads(3, C);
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

    fn setup_inconsistent(
        current: RawRegistryValue,
    ) -> (TempDir, MachineIdService, Arc<FakeRegistry>, String) {
        let (dir, service, registry) = setup(Some(A));
        let pre = service.create_manual_backup(None).unwrap();
        let journal = OperationJournal {
            schema_version: 1,
            operation_id: pre.record.operation_id.clone(),
            kind: OperationKind::Replace,
            stage: OperationStage::WriteAttempted,
            original: RawRegistryValue::from_guid(A),
            target: RawRegistryValue::from_guid(B),
            original_guid: A_UPPER.into(),
            target_guid: B.into(),
            pre_backup_id: pre.record.id.clone(),
            post_backup_id: None,
            created_at: now_millis(),
            updated_at: now_millis(),
            message: None,
        };
        write_journal(&service.paths, &journal).unwrap();
        registry.set_raw(current);
        let report = service.recover_pending().unwrap().unwrap();
        assert_eq!(report.status, TransactionStatus::Inconsistent);
        (dir, service, registry, pre.record.id)
    }

    #[test]
    fn inconsistent_ack_is_rejected_and_keeps_scene() {
        let (_dir, service, _registry, _pre_id) =
            setup_inconsistent(RawRegistryValue::from_guid(C));
        assert!(matches!(
            service.acknowledge_recovery(),
            Err(BackupError::PendingRecovery(_))
        ));
        assert!(service.read_recovery_report().unwrap().is_some());
        let report = service.recover_pending().unwrap().unwrap();
        assert_eq!(report.status, TransactionStatus::Inconsistent);
    }

    #[test]
    fn case_only_difference_restores_exact_bytes() {
        let (_dir, service, registry) = setup(Some(A));
        let backup_id = service.create_manual_backup(None).unwrap().record.id;
        registry.set_raw(RawRegistryValue::from_guid(A_UPPER));

        let listed = service.list_backups().unwrap();
        assert!(
            !listed[0].equals_current,
            "大小写不同的原始字节被误判为当前值"
        );
        let outcome = service.restore_backup(&backup_id).unwrap();
        assert_eq!(outcome.status, TransactionStatus::Committed);
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(A)));
    }

    #[test]
    fn preview_survives_permission_denied_and_retries() {
        let (_dir, service, registry) = setup(Some(A));
        let preview = service.preview_random_guid().unwrap();
        registry.set_writable(false);
        assert!(matches!(
            service.generate_from_preview(&preview.preview_id, None),
            Err(BackupError::InsufficientPermissions)
        ));
        registry.set_writable(true);
        let outcome = service
            .generate_from_preview(&preview.preview_id, Some("重试".into()))
            .unwrap();
        assert!(outcome.success);
        assert_eq!(
            registry.current(),
            Some(RawRegistryValue::from_guid(&preview.guid))
        );
    }

    #[test]
    fn list_backups_returns_newest_first() {
        let (_dir, service, _registry) = setup(Some(A));
        for _ in 0..3 {
            service.create_manual_backup(None).unwrap();
        }
        let mut store = BackupStore::load(&service.paths).unwrap();
        let stamps = [100u64, 300, 200];
        for (record, stamp) in store.backups.iter_mut().zip(stamps) {
            record.timestamp = stamp;
            *record = service.integrity.sign_record(record.clone()).unwrap();
        }
        store.save(&service.paths).unwrap();

        let listed = service.list_backups().unwrap();
        let order: Vec<u64> = listed.iter().map(|item| item.record.timestamp).collect();
        assert_eq!(order, vec![300, 200, 100]);
    }

    #[test]
    fn preflight_target_same_and_pending_precede_write_access() {
        let (_dir, service, registry) = setup(Some(A));
        registry.set_raw(RawRegistryValue::from_guid(A_UPPER));
        registry.set_writable(false);
        assert!(matches!(
            service.write_machine_guid(A_UPPER, None),
            Err(BackupError::TargetSameAsCurrent)
        ));

        let (_dir2, service2, registry2) = setup(Some(A));
        registry2.set_writable(false);
        pending_journal(
            &service2,
            OperationStage::WriteAttempted,
            &RawRegistryValue::from_guid(A),
            B,
        );
        registry2.set_raw(RawRegistryValue::from_guid(C));
        assert!(matches!(
            service2.restore_backup("pre_recovery_test"),
            Err(BackupError::PendingRecovery(_))
        ));
    }

    #[test]
    fn recover_from_inconsistent_restores_nonstandard_scene_and_never_resurrects() {
        let abnormal = RawRegistryValue {
            value_type: 3,
            raw_data_hex: to_hex(&[0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x42]),
        };
        let (dir, service, registry, pre_id) = setup_inconsistent(abnormal.clone());

        assert!(matches!(
            service.restore_backup(&pre_id),
            Err(BackupError::PendingRecovery(_))
        ));
        assert!(matches!(
            service.acknowledge_recovery(),
            Err(BackupError::PendingRecovery(_))
        ));

        let outcome = service
            .recover_from_inconsistent(&pre_id, Some(abnormal.raw_data_hex.to_uppercase()))
            .unwrap();
        assert!(outcome.success);
        assert_eq!(outcome.status, TransactionStatus::Committed);
        assert_eq!(registry.current(), Some(RawRegistryValue::from_guid(A)));

        let journal = read_journal(&service.paths).unwrap().unwrap();
        assert_eq!(journal.stage, OperationStage::Committed);
        let post_id = journal.post_backup_id.clone().expect("post id recorded");
        let store = BackupStore::load(&service.paths).unwrap();
        assert!(store.find(&post_id).is_some());

        assert!(service.recover_pending().unwrap().is_none());
        assert!(service.read_recovery_report().unwrap().is_none());
        service.acknowledge_recovery().unwrap();
        assert!(service.recover_pending().unwrap().is_none());
        assert!(service.read_recovery_report().unwrap().is_none());

        let rescue_dir = dir.path().join("data").join("rescue-snapshots");
        let entries: Vec<_> = fs::read_dir(&rescue_dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(entries.len(), 1, "必须恰好写入一份现场救援快照");
        let name = entries[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert!(
            name.starts_with("rescue-") && name.ends_with(".json"),
            "文件名不符合规范: {name}"
        );
        let snap: serde_json::Value =
            serde_json::from_slice(&fs::read(&entries[0]).unwrap()).unwrap();
        assert_eq!(snap["valueType"], 3);
        assert_eq!(
            snap["rawDataHex"].as_str().unwrap().to_ascii_lowercase(),
            abnormal.raw_data_hex
        );
        assert_eq!(snap["sha256"].as_str().unwrap().len(), 64);
        assert!(snap["capturedAt"].as_u64().unwrap() > 0);
    }

    #[test]
    fn recover_rejects_when_current_changed_since_report() {
        let (_dir, service, registry, pre_id) = setup_inconsistent(RawRegistryValue::from_guid(C));
        let report = service.read_recovery_report().unwrap().unwrap();
        let external = RawRegistryValue::from_guid("99999999-8888-4777-8666-555555555555");
        registry.set_raw(external.clone());

        let result =
            service.recover_from_inconsistent(&pre_id, report.current_raw_data_hex.clone());
        assert!(matches!(result, Err(BackupError::SourceChanged)));
        assert_eq!(registry.current(), Some(external));
        assert!(matches!(
            service.read_recovery_report().unwrap(),
            Some(ref r) if r.status == TransactionStatus::Inconsistent
        ));
    }

    #[test]
    fn recover_from_inconsistent_requires_inconsistent_and_valid_backup() {
        let (_dir, service, _registry) = setup(Some(A));
        assert!(matches!(
            service.recover_from_inconsistent("missing", None),
            Err(BackupError::PendingRecovery(_))
        ));

        let (_dir2, service2, _registry2, pre_id2) =
            setup_inconsistent(RawRegistryValue::from_guid(C));
        assert!(matches!(
            service2.recover_from_inconsistent("missing", None),
            Err(BackupError::BackupNotFound(_))
        ));
        let mut store = BackupStore::load(&service2.paths).unwrap();
        store.find_mut(&pre_id2).unwrap().hmac_sha256 = "00".repeat(32);
        store.save(&service2.paths).unwrap();
        assert!(matches!(
            service2.recover_from_inconsistent(&pre_id2, None),
            Err(BackupError::InvalidBackup(_))
        ));
    }

    #[test]
    fn preflight_with_elevation_never_runs_for_invalid_or_locked_and_preview_survives_uac_cancel() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (_dir, mut service, registry) = setup(Some(A));
        let calls = Arc::new(AtomicUsize::new(0));
        let hook_calls = calls.clone();
        service.elevate_fn = Arc::new(move |_, _, _, _, _| {
            hook_calls.fetch_add(1, Ordering::SeqCst);
            Err(BackupError::ElevationCancelled)
        });
        service.allow_elevation = true;
        registry.set_writable(false);

        assert!(matches!(
            service.write_machine_guid("00000000-0000-0000-0000-000000000000", None),
            Err(BackupError::InvalidGuidFormat(_))
        ));
        assert!(matches!(
            service.write_machine_guid("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF", None),
            Err(BackupError::InvalidGuidFormat(_))
        ));
        assert!(matches!(
            service.restore_backup("does_not_exist"),
            Err(BackupError::BackupNotFound(_))
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "无效目标不得触发提权");

        registry.set_raw(RawRegistryValue::from_guid(A_UPPER));
        assert!(matches!(
            service.write_machine_guid(A_UPPER, None),
            Err(BackupError::TargetSameAsCurrent)
        ));
        let current_backup_id = service.create_manual_backup(None).unwrap().record.id;
        assert!(matches!(
            service.restore_backup(&current_backup_id),
            Err(BackupError::TargetSameAsCurrent)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "同原始值目标不得触发提权");

        let (_dir2, mut locked_service, _locked_registry, pre_id2) =
            setup_inconsistent(RawRegistryValue::from_guid(C));
        let locked_calls = Arc::new(AtomicUsize::new(0));
        let hook_locked_calls = locked_calls.clone();
        locked_service.elevate_fn = Arc::new(move |_, _, _, _, _| {
            hook_locked_calls.fetch_add(1, Ordering::SeqCst);
            Err(BackupError::ElevationCancelled)
        });
        locked_service.allow_elevation = true;
        assert!(matches!(
            locked_service.write_machine_guid(B, None),
            Err(BackupError::PendingRecovery(_))
        ));
        assert!(matches!(
            locked_service.restore_backup(&pre_id2),
            Err(BackupError::PendingRecovery(_))
        ));
        assert_eq!(
            locked_calls.load(Ordering::SeqCst),
            0,
            "未决恢复锁不得触发提权"
        );

        // 有效目标确实走提权，UAC 取消后预览保留可重试。
        let preview = service.preview_random_guid().unwrap();
        assert!(matches!(
            service.generate_from_preview(&preview.preview_id, None),
            Err(BackupError::ElevationCancelled)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        registry.set_writable(true);
        let retry = service
            .generate_from_preview(&preview.preview_id, None)
            .unwrap();
        assert!(retry.success);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn source_changed_marks_aborted_and_operation_note_is_grouped() {
        let (_dir, service, registry) = setup(Some(A));
        // 预检读取 #1、事务 original 读取 #2，写前二次确认 #3 前源值被外部改动。
        registry.change_after_reads(3, C);
        assert!(matches!(
            service.write_machine_guid(B, Some("并发冲突说明".into())),
            Err(BackupError::SourceChanged)
        ));
        let store = BackupStore::load(&service.paths).unwrap();
        assert_eq!(store.aborted_operations.len(), 1);
        let listed = service.list_backups().unwrap();
        assert_eq!(listed.len(), 1, "中止的审计快照不删除");
        assert!(listed[0].aborted, "中止记录必须标记 aborted");

        let (_dir2, service2, _registry2) = setup(Some(A));
        let outcome = service2
            .write_machine_guid(B, Some("换机维护备注".into()))
            .unwrap();
        assert_eq!(
            outcome
                .pre_backup
                .as_ref()
                .unwrap()
                .operation_note
                .as_deref(),
            Some("换机维护备注")
        );
        assert_eq!(
            outcome
                .post_backup
                .as_ref()
                .unwrap()
                .operation_note
                .as_deref(),
            Some("换机维护备注")
        );
        assert_eq!(
            outcome.pre_backup.as_ref().unwrap().description.as_deref(),
            Some("换机维护备注")
        );
        let listed2 = service2.list_backups().unwrap();
        assert!(listed2
            .iter()
            .all(|item| item.operation_note.as_deref() == Some("换机维护备注")));
    }

    #[test]
    fn item_for_is_pure_in_memory_without_disk_reload() {
        let (_dir, service, registry) = setup(Some(A));
        let created = service
            .create_manual_backup(Some("内存映射".into()))
            .unwrap();
        let store = BackupStore::load(&service.paths).unwrap();
        let current_raw = registry.current();
        fs::remove_file(service.paths.backups()).unwrap();
        let item = service.item_for(&created.record, &store, current_raw.as_ref());
        assert_eq!(item.description.as_deref(), Some("内存映射"));
        assert_eq!(item.operation_note.as_deref(), Some("内存映射"));
        assert!(item.equals_current);
    }

    fn fixture_list_value() -> serde_json::Value {
        let dir = TempDir::new().unwrap();
        let registry = Arc::new(FakeRegistry::new(Some(A)));
        let service = MachineIdService::new(
            registry,
            DataPaths::at(dir.path().join("data")),
            IntegrityKey::test_key(),
        );
        let specs = [
            (
                "backup_manual_001",
                "manual_op_001",
                A,
                BackupReason::Manual,
                1_700_000_500u64,
                Some("手动备份说明"),
                false,
            ),
            (
                "backup_post_001",
                "op_fixture_001",
                B,
                BackupReason::PostReplace,
                1_700_000_400,
                Some("夜间换机维护"),
                false,
            ),
            (
                "backup_pre_001",
                "op_fixture_001",
                A,
                BackupReason::PreReplace,
                1_700_000_300,
                Some("夜间换机维护"),
                false,
            ),
            (
                "backup_pre_002",
                "op_fixture_abort",
                B,
                BackupReason::PreReplace,
                1_700_000_200,
                None,
                true,
            ),
            (
                "backup_pre_003",
                "op_fixture_003",
                A,
                BackupReason::PreRestore,
                1_700_000_150,
                None,
                false,
            ),
            (
                "backup_post_003",
                "op_fixture_003",
                C,
                BackupReason::PostRestore,
                1_700_000_100,
                None,
                false,
            ),
        ];
        let mut store = BackupStore::new();
        for (id, op, guid, reason, ts, note, aborted) in specs {
            let mut record = BackupRecord::new(
                id.into(),
                op.into(),
                &RawRegistryValue::from_guid(guid),
                reason,
            )
            .unwrap();
            record.timestamp = ts;
            store
                .backups
                .push(service.integrity.sign_record(record).unwrap());
            if let Some(text) = note {
                store
                    .operation_notes
                    .insert(op.to_string(), text.to_string());
                store.notes.insert(id.to_string(), text.to_string());
            }
            if aborted {
                store.aborted_operations.insert(op.to_string());
            }
        }
        store.save(&service.paths).unwrap();
        let items = service.list_backups().unwrap();
        assert_eq!(items.len(), 6);
        serde_json::to_value(items).unwrap()
    }

    #[test]
    fn list_backups_fixture_matches_real_rust_output() {
        let value = fixture_list_value();
        let text = include_str!("../../tests/fixtures/list-backups.json");
        let expected: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(value, expected);
        let parsed: Vec<BackupListItem> = serde_json::from_str(text).unwrap();
        assert_eq!(parsed.len(), 6);
        assert!(parsed.iter().all(|item| item.valid));
        assert!(parsed.windows(2).all(|w| {
            (w[0].record.timestamp, &w[0].record.id) >= (w[1].record.timestamp, &w[1].record.id)
        }));
        assert!(parsed.iter().any(|item| item.aborted));
        assert!(parsed
            .iter()
            .any(|item| item.operation_note.as_deref() == Some("夜间换机维护")));
        // 合成 GUID 常量，且不得包含本机真实数据。
        assert!(text.contains("550E8400-E29B-41D4-A716-446655440000"));
        assert!(text.contains("12345678-1234-4234-8234-123456789012"));
    }

    #[test]
    #[ignore]
    fn regenerate_list_backups_fixture() {
        let value = fixture_list_value();
        let text = format!("{}\n", serde_json::to_string_pretty(&value).unwrap());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/list-backups.json");
        fs::write(path, text).unwrap();
    }

    #[test]
    fn global_service_init_failure_is_not_cached() {
        let cell = OnceLock::new();
        let lock = Mutex::new(());
        let first = get_or_init_service(&cell, &lock, || {
            Err(BackupError::StorageError("临时磁盘占用".into()))
        });
        assert!(first.is_err());
        let second = get_or_init_service(&cell, &lock, || Ok(42u32)).unwrap();
        assert_eq!(*second, 42);
        let third = get_or_init_service(&cell, &lock, || {
            Err(BackupError::StorageError("不应再调用初始化".into()))
        })
        .unwrap();
        assert_eq!(*third, 42);
    }

    #[test]
    fn list_backups_tie_breaks_by_id_descending() {
        let (_dir, service, _registry) = setup(Some(A));
        for _ in 0..2 {
            service.create_manual_backup(None).unwrap();
        }
        let mut store = BackupStore::load(&service.paths).unwrap();
        for record in &mut store.backups {
            record.timestamp = 1_700_000_000;
            *record = service.integrity.sign_record(record.clone()).unwrap();
        }
        store.save(&service.paths).unwrap();
        let expected_high = store.backups.iter().map(|r| r.id.clone()).max().unwrap();
        let listed = service.list_backups().unwrap();
        assert_eq!(listed[0].record.id, expected_high);
    }
}

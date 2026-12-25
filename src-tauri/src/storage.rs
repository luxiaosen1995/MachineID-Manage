use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::integrity::IntegrityKey;
use crate::model::{
    now_millis, now_seconds, sha256_hex, BackupError, BackupRecord, OperationJournal,
    RawRegistryValue, RecoveryReport, SCHEMA_VERSION,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct DataPaths {
    pub root: PathBuf,
}

impl DataPaths {
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn backups(&self) -> PathBuf {
        self.root.join("backups.json")
    }

    pub fn journal(&self) -> PathBuf {
        self.root.join("operation.json")
    }

    pub fn recovery_report(&self) -> PathBuf {
        self.root.join("recovery-report.json")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.root.join("operation.lock")
    }

    pub fn integrity_key(&self) -> PathBuf {
        self.root.join("integrity.key")
    }

    pub fn rescue_snapshots(&self) -> PathBuf {
        self.root.join("rescue-snapshots")
    }

    pub fn ensure(&self) -> Result<(), BackupError> {
        fs::create_dir_all(&self.root).map_err(storage_error)?;
        Ok(())
    }
}

fn storage_error(error: std::io::Error) -> BackupError {
    BackupError::StorageError(format!("{}（错误类型: {:?}）", error, error.kind()))
}

/// Resolve the user-owned data directory.
///
/// Normal installs use `%LOCALAPPDATA%\\MachineID-Manage\\data`. A portable
/// layout is opt-in only when a `portable.mode` marker sits beside the executable.
/// `MACHINEID_DATA_DIR` is an explicit override for automation and recovery.
pub fn default_data_root() -> Result<PathBuf, BackupError> {
    if let Some(value) = std::env::var_os("MACHINEID_DATA_DIR") {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.mode").is_file() {
                return Ok(dir.join(".data"));
            }
        }
    }

    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .ok_or_else(|| BackupError::StorageError("无法确定当前用户的应用数据目录".into()))?;
        Ok(PathBuf::from(base).join("MachineID-Manage").join("data"))
    }

    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .ok_or_else(|| BackupError::StorageError("无法确定当前用户的应用数据目录".into()))?;
        Ok(base.join("MachineID-Manage").join("data"))
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), BackupError> {
    let parent = path
        .parent()
        .ok_or_else(|| BackupError::StorageError("目标文件没有父目录".to_string()))?;
    fs::create_dir_all(parent).map_err(storage_error)?;
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| BackupError::StorageError("目标文件名无效".into()))?;
    let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".{}.{}.{}.{}.tmp",
        filename,
        std::process::id(),
        now_millis(),
        nonce
    ));

    let write_result = (|| -> Result<(), BackupError> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(storage_error)?;
        file.write_all(bytes).map_err(storage_error)?;
        file.sync_all().map_err(storage_error)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }

    if path.exists() {
        let backup = path.with_file_name(format!("{filename}.bak"));
        let backup_tmp = path.with_file_name(format!(
            ".{filename}.bak.{}.{}.tmp",
            std::process::id(),
            now_millis()
        ));
        let backup_result = (|| -> Result<(), BackupError> {
            fs::copy(path, &backup_tmp).map_err(storage_error)?;
            OpenOptions::new()
                .write(true)
                .open(&backup_tmp)
                .and_then(|file| file.sync_all())
                .map_err(storage_error)?;
            if backup.exists() {
                fs::remove_file(&backup).map_err(storage_error)?;
            }
            fs::rename(&backup_tmp, &backup).map_err(storage_error)?;
            Ok(())
        })();
        if let Err(error) = backup_result {
            let _ = fs::remove_file(&backup_tmp);
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
    }

    if let Err(error) = rename_replace(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(storage_error(error));
    }
    Ok(())
}

#[cfg(windows)]
fn rename_replace(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let result = unsafe {
        MoveFileExW(
            PCWSTR(source_wide.as_ptr()),
            PCWSTR(destination_wide.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    result.map_err(|_| std::io::Error::last_os_error())
}

#[cfg(not(windows))]
fn rename_replace(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), BackupError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| BackupError::StorageError(format!("序列化失败: {error}")))?;
    atomic_write(path, &bytes)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStore {
    pub schema_version: u32,
    pub backups: Vec<BackupRecord>,
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
    #[serde(default)]
    pub operation_notes: BTreeMap<String, String>,
    #[serde(default)]
    pub aborted_operations: BTreeSet<String>,
}

impl BackupStore {
    pub fn new() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            backups: Vec::new(),
            notes: BTreeMap::new(),
            operation_notes: BTreeMap::new(),
            aborted_operations: BTreeSet::new(),
        }
    }

    pub fn load(paths: &DataPaths) -> Result<Self, BackupError> {
        fn read_checked(path: &Path) -> Result<BackupStore, BackupError> {
            let bytes = fs::read(path).map_err(storage_error)?;
            let store: BackupStore = serde_json::from_slice(&bytes)
                .map_err(|error| BackupError::StorageError(format!("备份库 JSON 损坏: {error}")))?;
            if store.schema_version != SCHEMA_VERSION {
                return Err(BackupError::StorageError(format!(
                    "不支持的备份库版本 {}",
                    store.schema_version
                )));
            }
            Ok(store)
        }

        let path = paths.backups();
        if !path.exists() {
            return Ok(Self::new());
        }
        match read_checked(&path) {
            Ok(store) => Ok(store),
            Err(main_error) => {
                let filename = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("backups.json");
                let bak = path.with_file_name(format!("{filename}.bak"));
                if bak.is_file() {
                    if let Ok(previous) = read_checked(&bak) {
                        // 仅回读上一代副本，不覆盖主文件以便保留现场。
                        return Ok(previous);
                    }
                }
                Err(main_error)
            }
        }
    }

    pub fn save(&self, paths: &DataPaths) -> Result<(), BackupError> {
        atomic_write_json(&paths.backups(), self)
    }

    pub fn find(&self, id: &str) -> Option<&BackupRecord> {
        self.backups.iter().find(|record| record.id == id)
    }

    #[cfg(test)]
    pub fn find_mut(&mut self, id: &str) -> Option<&mut BackupRecord> {
        self.backups.iter_mut().find(|record| record.id == id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupBundle {
    pub schema_version: u32,
    pub exported_at: u64,
    pub app_version: String,
    pub records: Vec<BackupRecord>,
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
}

pub const BUNDLE_SCHEMA_VERSION: u32 = 1;
pub const MAX_IMPORT_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub count: usize,
    pub sha256: String,
    pub skipped_invalid_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub path: String,
    pub imported: usize,
    pub skipped: usize,
}

pub fn export_bundle(
    paths: &DataPaths,
    target: &Path,
    key: &IntegrityKey,
) -> Result<ExportResult, BackupError> {
    let store = BackupStore::load(paths)?;
    let total_records = store.backups.len();
    let mut records = Vec::new();
    for record in store.backups {
        if key.verify_record(&record).is_ok() {
            records.push(record);
        }
    }
    let skipped_invalid_count = total_records - records.len();
    if records.is_empty() {
        return Err(BackupError::InvalidBackup("没有可导出的有效备份".into()));
    }
    let notes = store
        .notes
        .into_iter()
        .filter(|(id, _)| records.iter().any(|record| &record.id == id))
        .collect();
    let bundle = BackupBundle {
        schema_version: BUNDLE_SCHEMA_VERSION,
        exported_at: now_seconds(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        records,
        notes,
    };
    let bytes = serde_json::to_vec_pretty(&bundle)
        .map_err(|error| BackupError::StorageError(format!("导出序列化失败: {error}")))?;
    atomic_write(target, &bytes)?;
    Ok(ExportResult {
        path: target.to_string_lossy().into_owned(),
        count: bundle.records.len(),
        sha256: sha256_hex(&bytes),
        skipped_invalid_count,
    })
}

pub fn import_bundle(
    paths: &DataPaths,
    source: &Path,
    key: &IntegrityKey,
) -> Result<ImportResult, BackupError> {
    let metadata = fs::metadata(source).map_err(storage_error)?;
    if metadata.len() > MAX_IMPORT_BYTES {
        return Err(BackupError::InvalidBackup(format!(
            "导入文件超过大小上限 {} 字节",
            MAX_IMPORT_BYTES
        )));
    }
    let bytes = fs::read(source).map_err(storage_error)?;
    let bundle: BackupBundle = serde_json::from_slice(&bytes)
        .map_err(|error| BackupError::InvalidBackup(format!("导入 JSON 无效: {error}")))?;
    if bundle.schema_version != BUNDLE_SCHEMA_VERSION {
        return Err(BackupError::InvalidBackup(format!(
            "不支持的导入格式版本 {}",
            bundle.schema_version
        )));
    }
    if bundle.records.is_empty() {
        return Err(BackupError::InvalidBackup("导入文件不包含备份记录".into()));
    }
    for record in &bundle.records {
        // Transport bundles can come from another installation whose HMAC key
        // is unavailable. Validate structure/plain digest here and re-sign with
        // this installation's protected key before persisting.
        record.verify()?;
    }
    let mut seen = HashSet::new();
    for record in &bundle.records {
        if !seen.insert(record.id.clone()) {
            return Err(BackupError::ImportConflict(format!(
                "导入文件包含重复记录 {}",
                record.id
            )));
        }
    }

    let mut store = BackupStore::load(paths)?;
    let mut imported = 0usize;
    let mut skipped = 0usize;
    for record in bundle.records {
        let re_signed = key.sign_record(record.clone())?;
        match store.find(&record.id) {
            Some(existing) if same_signed_content(existing, &record) => {
                skipped += 1;
            }
            Some(_) => {
                return Err(BackupError::ImportConflict(format!(
                    "记录 ID 冲突且内容不同: {}",
                    record.id
                )));
            }
            None => {
                if let Some(note) = bundle.notes.get(&record.id) {
                    let trimmed: String = note.trim().chars().take(200).collect();
                    if !trimmed.is_empty() {
                        store.notes.insert(record.id.clone(), trimmed);
                    }
                }
                store.backups.push(re_signed);
                imported += 1;
            }
        }
    }
    if imported > 0 {
        store.save(paths)?;
    }
    Ok(ImportResult {
        path: source.to_string_lossy().into_owned(),
        imported,
        skipped,
    })
}

fn same_signed_content(existing: &BackupRecord, incoming: &BackupRecord) -> bool {
    let mut left = existing.clone();
    let mut right = incoming.clone();
    left.hmac_sha256.clear();
    right.hmac_sha256.clear();
    left == right
}

pub fn write_journal(paths: &DataPaths, journal: &OperationJournal) -> Result<(), BackupError> {
    atomic_write_json(&paths.journal(), journal)
}

pub fn read_journal(paths: &DataPaths) -> Result<Option<OperationJournal>, BackupError> {
    let path = paths.journal();
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path).map_err(storage_error)?;
    let journal = serde_json::from_slice(&bytes)
        .map_err(|error| BackupError::StorageError(format!("操作日志损坏: {error}")))?;
    Ok(Some(journal))
}

pub fn write_recovery_report(
    paths: &DataPaths,
    report: &RecoveryReport,
) -> Result<(), BackupError> {
    atomic_write_json(&paths.recovery_report(), report)
}

pub fn read_recovery_report(paths: &DataPaths) -> Result<Option<RecoveryReport>, BackupError> {
    let path = paths.recovery_report();
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path).map_err(storage_error)?;
    let report = serde_json::from_slice(&bytes)
        .map_err(|error| BackupError::StorageError(format!("恢复报告损坏: {error}")))?;
    Ok(Some(report))
}

pub fn acknowledge_recovery_report(paths: &DataPaths) -> Result<(), BackupError> {
    let path = paths.recovery_report();
    if path.exists() {
        fs::remove_file(path).map_err(storage_error)?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct LegacyStore {
    backups: Vec<LegacyBackup>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyBackup {
    id: String,
    guid: String,
    #[serde(default)]
    source: String,
    timestamp: u64,
    description: Option<String>,
}

/// Import the v2.2.0 `.data/backups.json` format once into the per-user
/// schema. The legacy file is left in place; the original bytes are rebuilt
/// from the stored GUID string and protected by a new checksum.
pub fn migrate_legacy_backups(
    legacy_path: &Path,
    paths: &DataPaths,
    key: &IntegrityKey,
) -> Result<usize, BackupError> {
    if !legacy_path.exists() {
        return Ok(0);
    }
    let bytes = fs::read(legacy_path).map_err(storage_error)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| BackupError::InvalidBackup(format!("旧备份格式无法解析: {error}")))?;
    if value.get("schemaVersion").is_some() {
        return Ok(0);
    }
    let legacy: LegacyStore = serde_json::from_value(value)
        .map_err(|error| BackupError::InvalidBackup(format!("旧备份字段不完整: {error}")))?;
    let same_file = legacy_path == paths.backups();
    let mut store = if !same_file && paths.backups().exists() {
        BackupStore::load(paths)?
    } else {
        BackupStore::new()
    };
    let mut imported = 0usize;
    for (index, old) in legacy.backups.into_iter().enumerate() {
        let raw = RawRegistryValue::from_guid(old.guid.trim());
        if raw.as_guid().is_none() {
            continue;
        }
        let safe_id: String = old
            .id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
            .take(80)
            .collect();
        let id = format!("legacy_{index}_{safe_id}");
        if store.find(&id).is_some() {
            continue;
        }
        let mut record = BackupRecord::new(
            id.clone(),
            "legacy_import".to_string(),
            &raw,
            crate::model::BackupReason::Manual,
        )?;
        record.timestamp = old.timestamp;
        record.source = if old.source.trim().is_empty() {
            crate::model::REGISTRY_SOURCE.to_string()
        } else {
            old.source
        };
        let record = key.sign_record(record)?;
        if let Some(note) = old.description.filter(|note| !note.trim().is_empty()) {
            store
                .notes
                .insert(id.clone(), note.chars().take(200).collect());
        }
        store.backups.push(record);
        imported += 1;
    }
    if imported > 0 {
        store.save(paths)?;
    }
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BackupReason;
    use tempfile::TempDir;

    const A: &str = "550e8400-e29b-41d4-a716-446655440000";
    const B: &str = "12345678-1234-4234-8234-123456789012";

    fn signed(id: &str, guid: &str, ts: u64, key: &IntegrityKey) -> BackupRecord {
        let mut record = BackupRecord::new(
            id.into(),
            format!("op_{id}"),
            &RawRegistryValue::from_guid(guid),
            BackupReason::Manual,
        )
        .unwrap();
        record.timestamp = ts;
        key.sign_record(record).unwrap()
    }

    #[test]
    fn corrupted_main_store_falls_back_to_bak_without_overwriting_main() {
        let dir = TempDir::new().unwrap();
        let paths = DataPaths::at(dir.path().join("data"));
        let key = IntegrityKey::test_key();
        let mut first = BackupStore::new();
        first.backups.push(signed("rec_1", A, 1, &key));
        first.save(&paths).unwrap();
        let mut second = first.clone();
        second.backups.push(signed("rec_2", B, 2, &key));
        second.save(&paths).unwrap();

        assert_eq!(BackupStore::load(&paths).unwrap().backups.len(), 2);
        let bak_path = paths.backups().with_file_name("backups.json.bak");
        assert!(bak_path.exists());

        fs::write(paths.backups(), b"{broken json").unwrap();
        let recovered = BackupStore::load(&paths).unwrap();
        assert_eq!(recovered.backups.len(), 1);
        assert_eq!(recovered.backups[0].id, "rec_1");
        assert_eq!(
            fs::read(paths.backups()).unwrap(),
            b"{broken json",
            "回退读取不得静默覆盖主文件"
        );

        fs::write(
            paths.backups(),
            br#"{"schemaVersion":99,"backups":[],"notes":{}}"#,
        )
        .unwrap();
        assert_eq!(BackupStore::load(&paths).unwrap().backups.len(), 1);

        fs::remove_file(bak_path).unwrap();
        assert!(BackupStore::load(&paths).is_err());
    }

    #[test]
    fn import_conflict_notes_limit_and_export_skipped_count() {
        let dir1 = TempDir::new().unwrap();
        let dir2 = TempDir::new().unwrap();
        let paths1 = DataPaths::at(dir1.path().join("data"));
        let paths2 = DataPaths::at(dir2.path().join("data"));
        let key = IntegrityKey::test_key();

        let mut store1 = BackupStore::new();
        store1.backups.push(signed("rec_1", A, 1, &key));
        store1.save(&paths1).unwrap();

        let bundle_path = dir1.path().join("bundle.json");
        let exported = export_bundle(&paths1, &bundle_path, &key).unwrap();
        assert_eq!(exported.count, 1);
        assert_eq!(exported.skipped_invalid_count, 0);
        assert_eq!(
            serde_json::to_value(&exported).unwrap()["skippedInvalidCount"],
            0
        );

        let mut bundle: BackupBundle =
            serde_json::from_slice(&fs::read(&bundle_path).unwrap()).unwrap();
        bundle
            .notes
            .insert("rec_1".into(), format!("  {}  ", "备".repeat(250)));
        fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        let imported = import_bundle(&paths2, &bundle_path, &key).unwrap();
        assert_eq!(imported.imported, 1);
        let store2 = BackupStore::load(&paths2).unwrap();
        assert_eq!(
            store2.notes.get("rec_1").map(|s| s.chars().count()),
            Some(200)
        );
        assert!(store2.notes.get("rec_1").unwrap().starts_with("备"));

        let mut conflicting = bundle.clone();
        conflicting.records[0].raw_data_hex = RawRegistryValue::from_guid(B).raw_data_hex;
        conflicting.records[0].guid = B.to_ascii_uppercase();
        conflicting.records[0].sha256 = conflicting.records[0].compute_sha256().unwrap();
        let conflict_path = dir1.path().join("conflict.json");
        fs::write(&conflict_path, serde_json::to_vec(&conflicting).unwrap()).unwrap();
        let conflict = import_bundle(&paths2, &conflict_path, &key);
        assert!(matches!(conflict, Err(BackupError::ImportConflict(_))));
        assert_eq!(conflict.unwrap_err().kind(), "importConflict");

        let mut mixed = store1.clone();
        mixed
            .backups
            .push(signed("rec_bad", B, 3, &IntegrityKey::test_key()));
        mixed.backups[1].hmac_sha256 = "00".repeat(32);
        mixed.save(&paths1).unwrap();
        let partial = export_bundle(&paths1, &dir1.path().join("partial.json"), &key).unwrap();
        assert_eq!(partial.count, 1);
        assert_eq!(partial.skipped_invalid_count, 1);
        assert_eq!(
            serde_json::to_value(&partial).unwrap()["skippedInvalidCount"],
            1
        );
    }
}

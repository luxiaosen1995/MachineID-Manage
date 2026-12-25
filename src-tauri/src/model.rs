use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MACHINE_GUID_KEY: &str = r"SOFTWARE\Microsoft\Cryptography";
pub const MACHINE_GUID_VALUE: &str = "MachineGuid";
pub const REGISTRY_SOURCE: &str = r"HKLM\SOFTWARE\Microsoft\Cryptography";
pub const REGISTRY_VIEW: &str = "registry64";
pub const REG_SZ_TYPE: u32 = 1;
pub const SCHEMA_VERSION: u32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("注册表读取失败: {0}")]
    RegistryError(String),
    #[error("注册表写入失败: {0}")]
    RegistryWriteError(String),
    #[error("MachineGuid 值不存在")]
    NotFound,
    #[error("备份无效: {0}")]
    InvalidBackup(String),
    #[error("备份存储失败: {0}")]
    StorageError(String),
    #[error("备份不存在: {0}")]
    BackupNotFound(String),
    #[error("无效的 GUID 格式: {0}")]
    InvalidGuidFormat(String),
    #[error("权限不足，需要管理员权限才能修改注册表")]
    InsufficientPermissions,
    #[error("当前 MachineGuid 不是标准 REG_SZ 格式，无法安全替换: {0}")]
    UnsupportedOriginal(String),
    #[error("目标机器码与当前值相同")]
    TargetSameAsCurrent,
    #[error("写前检查发现 MachineGuid 已被其他程序修改，操作已中止")]
    SourceChanged,
    #[error("预览已失效，请重新生成")]
    PreviewExpired,
    #[error("预览不存在或已被使用")]
    PreviewNotFound,
    #[error("另一个机器码操作正在进行")]
    OperationBusy,
    #[error("存在未完成的恢复操作，请先在恢复界面处理: {0}")]
    PendingRecovery(String),
    #[error("不能删除最后一份安全备份，请先导出备份")]
    LastSafetyBackup,
    #[error("当前系统不支持该功能（仅支持 Windows）")]
    #[allow(dead_code)]
    UnsupportedPlatform,
    #[error("用户取消了管理员权限提升")]
    ElevationCancelled,
    #[error("无法启动管理员提权助手: {0}")]
    ElevationFailed(String),
    #[error("提权助手通信失败: {0}")]
    HelperProtocol(String),
    #[error("导入备份 ID 冲突: {0}")]
    ImportConflict(String),
    #[error("提权助手业务错误 {0}: {1}")]
    HelperBusiness(String, String),
}

impl BackupError {
    pub fn kind(&self) -> &str {
        match self {
            Self::RegistryError(_) => "registryReadFailed",
            Self::RegistryWriteError(_) => "registryWriteFailed",
            Self::NotFound => "machineGuidNotFound",
            Self::InvalidBackup(_) => "invalidBackup",
            Self::StorageError(_) => "storageFailed",
            Self::BackupNotFound(_) => "backupNotFound",
            Self::InvalidGuidFormat(_) => "invalidGuid",
            Self::InsufficientPermissions => "insufficientPermissions",
            Self::UnsupportedOriginal(_) => "unsupportedOriginal",
            Self::TargetSameAsCurrent => "targetSameAsCurrent",
            Self::SourceChanged => "sourceChanged",
            Self::PreviewExpired => "previewExpired",
            Self::PreviewNotFound => "previewNotFound",
            Self::OperationBusy => "operationBusy",
            Self::PendingRecovery(_) => "pendingRecovery",
            Self::LastSafetyBackup => "lastSafetyBackup",
            Self::UnsupportedPlatform => "unsupportedPlatform",
            Self::ElevationCancelled => "elevationCancelled",
            Self::ElevationFailed(_) => "elevationFailed",
            Self::HelperProtocol(_) => "helperProtocol",
            Self::ImportConflict(_) => "importConflict",
            Self::HelperBusiness(code, _) => code.as_str(),
        }
    }

    pub fn user_message(&self) -> String {
        match self {
            Self::InsufficientPermissions => "权限不足，需要管理员权限才能执行此操作".to_string(),
            Self::InvalidGuidFormat(_) => "GUID 格式无效，请检查输入".to_string(),
            Self::NotFound => "未找到 MachineGuid，系统可能尚未初始化".to_string(),
            Self::BackupNotFound(_) => "指定的备份不存在".to_string(),
            Self::RegistryWriteError(_) => "注册表写入失败，请检查权限或系统状态".to_string(),
            Self::RegistryError(_) => "注册表读取失败，请检查系统状态".to_string(),
            Self::StorageError(_) => {
                "存储操作失败，请检查磁盘空间和当前用户数据目录权限".to_string()
            }
            Self::InvalidBackup(_) => {
                "备份无效、已损坏或未通过本地完整性校验，已拒绝该操作".to_string()
            }
            Self::UnsupportedOriginal(_) => {
                "当前 MachineGuid 不是标准 REG_SZ 格式，无法安全替换".to_string()
            }
            Self::TargetSameAsCurrent => "目标机器码与当前值相同".to_string(),
            Self::SourceChanged => {
                "检测到 MachineGuid 已被其他程序修改，操作已中止且未覆盖".to_string()
            }
            Self::PreviewExpired => "生成的 GUID 预览已过期，请重新生成".to_string(),
            Self::PreviewNotFound => "预览不存在或已被使用，请重新生成".to_string(),
            Self::OperationBusy => "另一个机器码操作正在进行，请稍后重试".to_string(),
            Self::PendingRecovery(_) => {
                "检测到未完成或状态不一致的操作，请先处理恢复提示".to_string()
            }
            Self::LastSafetyBackup => {
                "这是当前机器码最后一份安全备份，请确认后再删除或先导出".to_string()
            }
            Self::UnsupportedPlatform => "当前操作系统不支持此功能".to_string(),
            Self::ElevationCancelled => "已取消管理员提权，未执行任何修改".to_string(),
            Self::ElevationFailed(_) => {
                "无法启动管理员提权助手，请检查系统 UAC 状态后重试".to_string()
            }
            Self::HelperProtocol(_) => "提权助手未能完成操作，请重试或查看应用日志".to_string(),
            Self::ImportConflict(_) => {
                "备份记录 ID 与现有备份冲突且内容不同，请检查冲突项后重试".to_string()
            }
            Self::HelperBusiness(_, message) => message.clone(),
        }
    }
}

/// A lossless snapshot of the raw registry value. `rawDataHex` is the exact
/// little-endian value data returned by the Windows registry, not a re-encoded GUID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRegistryValue {
    pub value_type: u32,
    pub raw_data_hex: String,
}

impl RawRegistryValue {
    pub fn from_bytes(value_type: u32, bytes: Vec<u8>) -> Self {
        Self {
            value_type,
            raw_data_hex: to_hex(&bytes),
        }
    }

    pub fn from_guid(guid: &str) -> Self {
        Self::from_bytes(REG_SZ_TYPE, encode_reg_sz(guid))
    }

    /// Compare registry type and exact value bytes (hex casing is irrelevant).
    pub fn same_raw(&self, other: &Self) -> bool {
        self.value_type == other.value_type
            && self.raw_data_hex.eq_ignore_ascii_case(&other.raw_data_hex)
    }

    pub fn bytes(&self) -> Result<Vec<u8>, BackupError> {
        from_hex(&self.raw_data_hex)
            .ok_or_else(|| BackupError::InvalidBackup("rawDataHex 不是有效十六进制".into()))
    }

    #[allow(clippy::chunks_exact_to_as_chunks)] // keep the documented Rust 1.70 MSRV
    pub fn as_guid(&self) -> Option<String> {
        if self.value_type != REG_SZ_TYPE {
            return None;
        }
        let bytes = self.bytes().ok()?;
        if bytes.is_empty() || bytes.len() % 2 != 0 {
            return None;
        }
        let mut units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        while units.last() == Some(&0) {
            units.pop();
        }
        let raw = String::from_utf16(&units).ok()?;
        canonical_guid(&raw).ok()
    }
}

pub fn is_canonical_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

pub fn canonical_guid(value: &str) -> Result<String, BackupError> {
    let trimmed = value.trim();
    if !is_canonical_guid(trimmed) {
        return Err(BackupError::InvalidGuidFormat(value.to_string()));
    }
    Ok(trimmed.to_ascii_uppercase())
}

pub fn is_placeholder_guid(normalized_guid: &str) -> bool {
    normalized_guid == "00000000-0000-0000-0000-000000000000"
        || normalized_guid == "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"
}

pub fn validate_new_target(value: &str) -> Result<String, BackupError> {
    let normalized = canonical_guid(value)?;
    if is_placeholder_guid(&normalized) {
        return Err(BackupError::InvalidGuidFormat(
            "全 0 与全 F 的占位 GUID 不能作为新机器码".into(),
        ));
    }
    Ok(normalized)
}

/// Returns the canonical (uppercase, hyphenated) newly generated UUID v4.
pub fn generate_random_guid() -> Result<String, BackupError> {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{:02x}", byte)).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
    .to_ascii_uppercase())
}

pub fn encode_reg_sz(value: &str) -> Vec<u8> {
    value
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(|unit| unit.to_le_bytes())
        .collect()
}

pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

#[allow(clippy::manual_is_multiple_of, clippy::chunks_exact_to_as_chunks)]
pub fn from_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 || !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        output.push(((hi << 4) | lo) as u8);
    }
    Some(output)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    to_hex(&digest)
}

pub fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupReason {
    Manual,
    PreReplace,
    PostReplace,
    PreRestore,
    PostRestore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRecord {
    pub id: String,
    pub operation_id: String,
    pub guid: String,
    pub source: String,
    pub timestamp: u64,
    pub reason: BackupReason,
    pub registry_path: String,
    pub registry_view: String,
    pub value_type: u32,
    pub raw_data_hex: String,
    pub sha256: String,
    #[serde(default)]
    pub hmac_sha256: String,
    pub app_version: String,
}

impl BackupRecord {
    pub fn new(
        id: String,
        operation_id: String,
        value: &RawRegistryValue,
        reason: BackupReason,
    ) -> Result<Self, BackupError> {
        let guid = value
            .as_guid()
            .ok_or_else(|| BackupError::UnsupportedOriginal("不是标准 REG_SZ GUID".into()))?;
        let mut record = Self {
            id,
            operation_id,
            guid,
            source: REGISTRY_SOURCE.to_string(),
            timestamp: now_seconds(),
            reason,
            registry_path: MACHINE_GUID_KEY.to_string(),
            registry_view: REGISTRY_VIEW.to_string(),
            value_type: value.value_type,
            raw_data_hex: value.raw_data_hex.clone(),
            sha256: String::new(),
            hmac_sha256: String::new(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        };
        record.sha256 = record.compute_sha256()?;
        Ok(record)
    }

    pub fn compute_sha256(&self) -> Result<String, BackupError> {
        let mut copy = self.clone();
        copy.sha256.clear();
        copy.hmac_sha256.clear();
        let bytes = serde_json::to_vec(&copy)
            .map_err(|error| BackupError::InvalidBackup(format!("序列化失败: {error}")))?;
        Ok(sha256_hex(&bytes))
    }

    /// Bytes covered by the local HMAC. The HMAC authenticates the digest and
    /// every persisted field except itself.
    pub fn hmac_payload(&self) -> Result<Vec<u8>, BackupError> {
        let mut copy = self.clone();
        copy.hmac_sha256.clear();
        serde_json::to_vec(&copy)
            .map_err(|error| BackupError::InvalidBackup(format!("序列化失败: {error}")))
    }

    pub fn verify(&self) -> Result<(), BackupError> {
        if self.registry_path.trim().is_empty() || self.registry_view.trim().is_empty() {
            return Err(BackupError::InvalidBackup(
                "备份缺少注册表路径或视图信息".into(),
            ));
        }
        if self.value_type != REG_SZ_TYPE {
            return Err(BackupError::InvalidBackup(format!(
                "不支持的注册表值类型 {}",
                self.value_type
            )));
        }
        let computed = self.compute_sha256()?;
        if computed != self.sha256 {
            return Err(BackupError::InvalidBackup("SHA-256 校验和不匹配".into()));
        }
        let raw = RawRegistryValue {
            value_type: self.value_type,
            raw_data_hex: self.raw_data_hex.clone(),
        };
        let actual_guid = raw
            .as_guid()
            .ok_or_else(|| BackupError::InvalidBackup("原始数据不是有效 GUID".into()))?;
        if actual_guid != canonical_guid(&self.guid)? {
            return Err(BackupError::InvalidBackup(
                "归一化 GUID 与原始数据不一致".into(),
            ));
        }
        Ok(())
    }

    pub fn raw_value(&self) -> Result<RawRegistryValue, BackupError> {
        self.verify()?;
        Ok(RawRegistryValue {
            value_type: self.value_type,
            raw_data_hex: self.raw_data_hex.clone(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupListItem {
    #[serde(flatten)]
    pub record: BackupRecord,
    pub description: Option<String>,
    pub valid: bool,
    pub error: Option<String>,
    pub restorable: bool,
    pub equals_current: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_note: Option<String>,
    #[serde(default)]
    pub aborted: bool,
}

/// Structured, serializable error contract shared by all Tauri commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TransactionStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_guid: Option<String>,
}

impl CommandError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status: None,
            current_guid: None,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internalError", message)
    }
}

impl From<BackupError> for CommandError {
    fn from(error: BackupError) -> Self {
        Self {
            code: error.kind().to_string(),
            message: error.user_message(),
            status: None,
            current_guid: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransactionStatus {
    Committed,
    RolledBack,
    Inconsistent,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OperationKind {
    Replace,
    Generate,
    Restore,
}

impl OperationKind {
    pub fn pre_reason(&self) -> BackupReason {
        match self {
            Self::Restore => BackupReason::PreRestore,
            _ => BackupReason::PreReplace,
        }
    }

    pub fn post_reason(&self) -> BackupReason {
        match self {
            Self::Restore => BackupReason::PostRestore,
            _ => BackupReason::PostReplace,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationStage {
    Prepared,
    WriteAttempted,
    Committed,
    RollingBack,
    RolledBack,
    Inconsistent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationJournal {
    pub schema_version: u32,
    pub operation_id: String,
    pub kind: OperationKind,
    pub stage: OperationStage,
    pub original: RawRegistryValue,
    pub target: RawRegistryValue,
    pub original_guid: String,
    pub target_guid: String,
    pub pre_backup_id: String,
    pub post_backup_id: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryReport {
    pub operation_id: String,
    pub kind: OperationKind,
    pub status: TransactionStatus,
    pub was_interrupted: bool,
    pub original_guid: String,
    pub target_guid: String,
    pub current_guid: Option<String>,
    pub current_raw_data_hex: Option<String>,
    pub backup_id: String,
    pub message: String,
    pub reported_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPreview {
    pub preview_id: String,
    pub guid: String,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionOutcome {
    pub success: bool,
    pub status: TransactionStatus,
    pub previous_guid: String,
    pub new_guid: String,
    pub current_guid: Option<String>,
    pub pre_backup: Option<BackupListItem>,
    pub post_backup: Option<BackupListItem>,
    pub warnings: Vec<String>,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transaction_outcome_matches_shared_json_fixture() {
        let outcome = TransactionOutcome {
            success: true,
            status: TransactionStatus::Committed,
            previous_guid: "550E8400-E29B-41D4-A716-446655440000".into(),
            new_guid: "12345678-1234-4234-8234-123456789012".into(),
            current_guid: Some("12345678-1234-4234-8234-123456789012".into()),
            pre_backup: None,
            post_backup: None,
            warnings: Vec::new(),
            message: "committed".into(),
        };
        let actual = serde_json::to_value(outcome).unwrap();
        let expected: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/transaction-outcome.json"
        ))
        .unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn command_error_serializes_camel_case_and_business_codes() {
        let err = CommandError::from(BackupError::ImportConflict("rec_1".into()));
        assert_eq!(err.code, "importConflict");
        assert!(!err.message.is_empty());
        let value = serde_json::to_value(&err).unwrap();
        assert_eq!(value["code"], "importConflict");
        assert!(value.get("message").is_some());

        let with_status = CommandError {
            code: "sourceChanged".into(),
            message: "源值已变化".into(),
            status: Some(TransactionStatus::Inconsistent),
            current_guid: Some("550E8400-E29B-41D4-A716-446655440000".into()),
        };
        let value = serde_json::to_value(with_status).unwrap();
        assert_eq!(value["status"], "inconsistent");
        assert_eq!(value["currentGuid"], "550E8400-E29B-41D4-A716-446655440000");

        let business = CommandError::from(BackupError::HelperBusiness(
            "targetSameAsCurrent".into(),
            "目标机器码与当前值相同".into(),
        ));
        assert_eq!(business.code, "targetSameAsCurrent");
        assert_eq!(business.message, "目标机器码与当前值相同");
    }

    #[test]
    fn record_verify_rejects_empty_registry_metadata() {
        let mut record = BackupRecord::new(
            "rec".into(),
            "op".into(),
            &RawRegistryValue::from_guid("550e8400-e29b-41d4-a716-446655440000"),
            BackupReason::Manual,
        )
        .unwrap();
        record.registry_path = "  ".into();
        record.sha256 = record.compute_sha256().unwrap();
        assert!(record.verify().is_err());

        record.registry_path = MACHINE_GUID_KEY.into();
        record.registry_view = "".into();
        record.sha256 = record.compute_sha256().unwrap();
        assert!(record.verify().is_err());
    }
}

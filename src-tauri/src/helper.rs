use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::integrity::IntegrityKey;
use crate::machine_id::MachineIdService;
use crate::model::{
    generate_random_guid, now_millis, BackupError, OperationKind, TransactionOutcome,
    TransactionStatus,
};
use crate::registry::default_registry;
use crate::storage::{atomic_write_json, DataPaths};

const HELPER_SCHEMA_VERSION: u32 = 1;
const REQUEST_TTL_MS: u64 = 5 * 60 * 1000;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);
const REQUEST_DIR: &str = "helper-requests";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperRequest {
    pub schema_version: u32,
    pub request_id: String,
    pub kind: OperationKind,
    pub target_guid: Option<String>,
    pub backup_id: Option<String>,
    pub description: Option<String>,
    pub data_dir: String,
    pub expires_at: u64,
    #[serde(default)]
    pub hmac_sha256: String,
}

impl HelperRequest {
    fn hmac_payload(&self) -> Result<Vec<u8>, BackupError> {
        let mut copy = self.clone();
        copy.hmac_sha256.clear();
        serde_json::to_vec(&copy)
            .map_err(|error| BackupError::HelperProtocol(format!("请求序列化失败: {error}")))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperResponse {
    pub schema_version: u32,
    pub request_id: String,
    pub success: bool,
    pub status: Option<TransactionStatus>,
    pub previous_guid: String,
    pub new_guid: String,
    pub current_guid: Option<String>,
    pub warnings: Vec<String>,
    pub message: String,
    pub error: Option<String>,
    #[serde(default)]
    pub hmac_sha256: String,
}

impl HelperResponse {
    fn hmac_payload(&self) -> Result<Vec<u8>, BackupError> {
        let mut copy = self.clone();
        copy.hmac_sha256.clear();
        serde_json::to_vec(&copy)
            .map_err(|error| BackupError::HelperProtocol(format!("响应序列化失败: {error}")))
    }
}

fn request_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(REQUEST_DIR)
}

fn validate_data_dir(data_dir: &Path) -> Result<PathBuf, BackupError> {
    let canonical = fs::canonicalize(data_dir)
        .map_err(|_| BackupError::HelperProtocol("数据目录不存在".into()))?;
    let is_standard = canonical.ends_with(Path::new("MachineID-Manage").join("data"));
    let is_portable = canonical
        .file_name()
        .map(|name| name == ".data")
        .unwrap_or(false)
        && canonical
            .parent()
            .map(|parent| parent.join("portable.mode").is_file())
            .unwrap_or(false);
    if !is_standard && !is_portable {
        return Err(BackupError::HelperProtocol("数据目录不在受信任位置".into()));
    }
    Ok(canonical)
}

fn sign_request(
    mut request: HelperRequest,
    key: &IntegrityKey,
) -> Result<HelperRequest, BackupError> {
    let payload = request.hmac_payload()?;
    request.hmac_sha256 = key.sign_raw(&payload);
    Ok(request)
}

fn verify_request(request: &HelperRequest, key: &IntegrityKey) -> Result<(), BackupError> {
    if request.schema_version != HELPER_SCHEMA_VERSION {
        return Err(BackupError::HelperProtocol("不支持的提权请求版本".into()));
    }
    if now_millis() > request.expires_at {
        return Err(BackupError::HelperProtocol("提权请求已过期".into()));
    }
    if !key.verify_raw(&request.hmac_payload()?, &request.hmac_sha256) {
        return Err(BackupError::HelperProtocol("提权请求签名无效".into()));
    }
    match request.kind {
        OperationKind::Replace | OperationKind::Generate => {
            if request
                .target_guid
                .as_deref()
                .unwrap_or_default()
                .is_empty()
            {
                return Err(BackupError::HelperProtocol("提权请求缺少目标 GUID".into()));
            }
        }
        OperationKind::Restore => {
            if request.backup_id.as_deref().unwrap_or_default().is_empty() {
                return Err(BackupError::HelperProtocol("提权请求缺少备份 ID".into()));
            }
        }
    }
    Ok(())
}

fn sign_response(
    mut response: HelperResponse,
    key: &IntegrityKey,
) -> Result<HelperResponse, BackupError> {
    let payload = response.hmac_payload()?;
    response.hmac_sha256 = key.sign_raw(&payload);
    Ok(response)
}

fn verify_response(response: &HelperResponse, key: &IntegrityKey) -> Result<(), BackupError> {
    if response.schema_version != HELPER_SCHEMA_VERSION {
        return Err(BackupError::HelperProtocol("不支持的提权响应版本".into()));
    }
    if !key.verify_raw(&response.hmac_payload()?, &response.hmac_sha256) {
        return Err(BackupError::HelperProtocol("提权响应签名无效".into()));
    }
    Ok(())
}

/// Parent-side entry point: create a signed one-shot request, show UAC for the
/// narrow helper mode, and wait for its signed result.
pub fn run_elevated_operation(
    service: &MachineIdService,
    kind: OperationKind,
    target_guid: Option<String>,
    backup_id: Option<String>,
    description: Option<String>,
) -> Result<TransactionOutcome, BackupError> {
    let data_dir = fs::canonicalize(service.data_paths().root.clone())
        .map_err(|error| BackupError::StorageError(format!("无法规范化数据目录: {error}")))?;
    let request_id = format!("helper_{}", generate_random_guid()?.to_lowercase());
    let request = sign_request(
        HelperRequest {
            schema_version: HELPER_SCHEMA_VERSION,
            request_id: request_id.clone(),
            kind,
            target_guid,
            backup_id,
            description,
            data_dir: data_dir.to_string_lossy().into_owned(),
            expires_at: now_millis() + REQUEST_TTL_MS,
            hmac_sha256: String::new(),
        },
        service.integrity_key(),
    )?;
    let dir = request_dir(&data_dir);
    fs::create_dir_all(&dir)
        .map_err(|error| BackupError::StorageError(format!("无法创建提权请求目录: {error}")))?;
    let request_path = dir.join(format!("{request_id}.json"));
    let response_path = dir.join(format!("{request_id}.response.json"));
    atomic_write_json(&request_path, &request)?;
    if let Err(error) = crate::platform::permissions::run_elevated_helper(&request_path) {
        let _ = fs::remove_file(&request_path);
        return Err(error);
    }

    let deadline = Instant::now() + RESPONSE_TIMEOUT;
    loop {
        if response_path.exists() {
            let bytes = fs::read(&response_path).map_err(|error| {
                BackupError::HelperProtocol(format!("读取提权响应失败: {error}"))
            })?;
            let _ = fs::remove_file(&request_path);
            let _ = fs::remove_file(&response_path);
            let response: HelperResponse = serde_json::from_slice(&bytes).map_err(|error| {
                BackupError::HelperProtocol(format!("提权响应格式无效: {error}"))
            })?;
            if response.request_id != request_id {
                return Err(BackupError::HelperProtocol("提权响应与请求不匹配".into()));
            }
            verify_response(&response, service.integrity_key())?;
            if let Some(error) = response.error {
                return Err(BackupError::HelperProtocol(error));
            }
            let status = response.status.unwrap_or(TransactionStatus::Interrupted);
            return Ok(TransactionOutcome {
                success: response.success,
                status,
                previous_guid: response.previous_guid,
                new_guid: response.new_guid,
                current_guid: response.current_guid,
                pre_backup: None,
                post_backup: None,
                warnings: response.warnings,
                message: response.message,
            });
        }
        if Instant::now() >= deadline {
            let _ = fs::remove_file(&request_path);
            return Err(BackupError::HelperProtocol(
                "等待管理员提权助手响应超时；若已写入，下次启动会按操作日志核对".into(),
            ));
        }
        thread::sleep(Duration::from_millis(80));
    }
}

/// Elevated-side entry point. Processes exactly one signed request and exits.
pub fn run_helper_from_path(request_path: &Path) -> i32 {
    match handle_request(request_path) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("提高权限助手失败: {error}");
            1
        }
    }
}

fn handle_request(request_path: &Path) -> Result<(), BackupError> {
    let bytes = fs::read(request_path)
        .map_err(|error| BackupError::HelperProtocol(format!("读取请求失败: {error}")))?;
    let request: HelperRequest = serde_json::from_slice(&bytes)
        .map_err(|error| BackupError::HelperProtocol(format!("请求 JSON 无效: {error}")))?;
    let data_dir = validate_data_dir(Path::new(&request.data_dir))?;
    let request_parent = request_path
        .parent()
        .ok_or_else(|| BackupError::HelperProtocol("请求路径无效".into()))?;
    let canonical_parent = fs::canonicalize(request_parent)
        .map_err(|_| BackupError::HelperProtocol("无法解析请求目录".into()))?;
    if canonical_parent != request_dir(&data_dir) {
        return Err(BackupError::HelperProtocol(
            "请求文件不在受信任的数据目录".into(),
        ));
    }

    let paths = DataPaths::at(data_dir.clone());
    let key = IntegrityKey::load_existing(&paths.integrity_key())?;
    verify_request(&request, &key)?;
    let service = MachineIdService::new(default_registry(), paths, key.clone());
    process_request(&service, &request, request_path, &key)
}

fn process_request(
    service: &MachineIdService,
    request: &HelperRequest,
    request_path: &Path,
    key: &IntegrityKey,
) -> Result<(), BackupError> {
    let data_dir = service.data_paths().root.clone();
    let result = match request.kind {
        OperationKind::Replace | OperationKind::Generate => service.write_machine_guid(
            request.target_guid.as_deref().unwrap_or_default(),
            request.description.clone(),
        ),
        OperationKind::Restore => {
            service.restore_backup(request.backup_id.as_deref().unwrap_or_default())
        }
    };

    let response = match result {
        Ok(outcome) => HelperResponse {
            schema_version: HELPER_SCHEMA_VERSION,
            request_id: request.request_id.clone(),
            success: outcome.success,
            status: Some(outcome.status),
            previous_guid: outcome.previous_guid,
            new_guid: outcome.new_guid,
            current_guid: outcome.current_guid,
            warnings: outcome.warnings,
            message: outcome.message,
            error: None,
            hmac_sha256: String::new(),
        },
        Err(error) => HelperResponse {
            schema_version: HELPER_SCHEMA_VERSION,
            request_id: request.request_id.clone(),
            success: false,
            status: None,
            previous_guid: String::new(),
            new_guid: String::new(),
            current_guid: None,
            warnings: Vec::new(),
            message: String::new(),
            error: Some(error.user_message()),
            hmac_sha256: String::new(),
        },
    };
    let signed = sign_response(response, key)?;
    let response_path =
        request_dir(&data_dir).join(format!("{}.response.json", request.request_id));
    atomic_write_json(&response_path, &signed)?;
    let _ = fs::remove_file(request_path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use tempfile::TempDir;

    use crate::registry::fake::FakeRegistry;

    const A: &str = "550e8400-e29b-41d4-a716-446655440000";
    const B: &str = "12345678-1234-4234-8234-123456789012";

    fn signed_request(kind: OperationKind, data_dir: &Path, request_id: &str) -> HelperRequest {
        sign_request(
            HelperRequest {
                schema_version: HELPER_SCHEMA_VERSION,
                request_id: request_id.into(),
                kind,
                target_guid: Some(B.into()),
                backup_id: None,
                description: Some("提权测试".into()),
                data_dir: data_dir.to_string_lossy().into_owned(),
                expires_at: now_millis() + REQUEST_TTL_MS,
                hmac_sha256: String::new(),
            },
            &IntegrityKey::test_key(),
        )
        .unwrap()
    }

    #[test]
    fn signed_request_runs_exactly_one_transaction_and_returns_signed_response() {
        let dir = TempDir::new().unwrap();
        let data_dir = dir.path().join("MachineID-Manage").join("data");
        let dir_handle = request_dir(&data_dir);
        fs::create_dir_all(&dir_handle).unwrap();
        let canonical = validate_data_dir(&data_dir).unwrap();
        let key = IntegrityKey::test_key();
        let registry = Arc::new(FakeRegistry::new(Some(A)));
        let service = MachineIdService::new(
            registry.clone(),
            DataPaths::at(data_dir.clone()),
            key.clone(),
        );
        let request = signed_request(OperationKind::Replace, &canonical, "helper_test");
        verify_request(&request, &key).unwrap();
        let request_path = dir_handle.join("helper_test.json");
        atomic_write_json(&request_path, &request).unwrap();

        process_request(&service, &request, &request_path, &key).unwrap();
        assert!(!request_path.exists());
        let response_path = dir_handle.join("helper_test.response.json");
        let response: HelperResponse =
            serde_json::from_slice(&fs::read(&response_path).unwrap()).unwrap();
        verify_response(&response, &key).unwrap();
        assert!(response.success);
        assert_eq!(response.status, Some(TransactionStatus::Committed));
        assert_eq!(response.new_guid, B);
        assert_eq!(
            registry.current(),
            Some(crate::model::RawRegistryValue::from_guid(B))
        );
    }

    #[test]
    fn tampered_or_expired_helper_requests_are_rejected() {
        let dir = TempDir::new().unwrap();
        let data_dir = dir.path().join("MachineID-Manage").join("data");
        fs::create_dir_all(&data_dir).unwrap();
        let canonical = validate_data_dir(&data_dir).unwrap();
        let key = IntegrityKey::test_key();

        let mut tampered = signed_request(OperationKind::Replace, &canonical, "helper_tamper");
        tampered.target_guid = Some("11111111-2222-4333-8444-555555555555".into());
        assert!(matches!(
            verify_request(&tampered, &key),
            Err(BackupError::HelperProtocol(message)) if message.contains("签名无效")
        ));

        let mut expired = signed_request(OperationKind::Replace, &canonical, "helper_expired");
        expired.expires_at = 0;
        expired = sign_request(expired, &key).unwrap();
        assert!(matches!(
            verify_request(&expired, &key),
            Err(BackupError::HelperProtocol(message)) if message.contains("过期")
        ));

        let mut response = HelperResponse {
            schema_version: HELPER_SCHEMA_VERSION,
            request_id: "helper_test".into(),
            success: true,
            status: Some(TransactionStatus::Committed),
            previous_guid: A.into(),
            new_guid: B.into(),
            current_guid: Some(B.into()),
            warnings: Vec::new(),
            message: "ok".into(),
            error: None,
            hmac_sha256: String::new(),
        };
        response = sign_response(response, &key).unwrap();
        response.new_guid = "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA".into();
        assert!(matches!(
            verify_response(&response, &key),
            Err(BackupError::HelperProtocol(message)) if message.contains("签名无效")
        ));
    }

    #[test]
    fn arbitrary_data_directories_are_not_executable_helper_targets() {
        let dir = TempDir::new().unwrap();
        let arbitrary = dir.path().join("arbitrary");
        fs::create_dir_all(&arbitrary).unwrap();
        assert!(matches!(
            validate_data_dir(&arbitrary),
            Err(BackupError::HelperProtocol(_))
        ));
    }
}

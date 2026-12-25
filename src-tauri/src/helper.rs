use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::integrity::IntegrityKey;
use crate::machine_id::MachineIdService;
use crate::model::{
    generate_random_guid, now_millis, BackupError, OperationKind, TransactionOutcome,
    TransactionStatus,
};
use crate::registry::{default_registry, RegistryBackend};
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
    pub error_code: Option<String>,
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

fn is_safe_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn is_cancelled(request_path: &Path) -> bool {
    let Some(stem) = request_path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let Some(parent) = request_path.parent() else {
        return false;
    };
    parent.join(format!("{stem}.cancel")).is_file()
}

fn helper_failure_message(error: &BackupError) -> String {
    match error {
        BackupError::HelperProtocol(detail) if !detail.trim().is_empty() => detail.clone(),
        BackupError::HelperBusiness(_, message) => message.clone(),
        _ => error.user_message(),
    }
}

fn verify_request(request: &HelperRequest, key: &IntegrityKey) -> Result<(), BackupError> {
    if !is_safe_id(&request.request_id) {
        return Err(BackupError::HelperProtocol("提权请求 ID 无效".into()));
    }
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

impl HelperResponse {
    fn from_outcome(request_id: &str, outcome: TransactionOutcome) -> Self {
        Self {
            schema_version: HELPER_SCHEMA_VERSION,
            request_id: request_id.to_string(),
            success: outcome.success,
            status: Some(outcome.status),
            previous_guid: outcome.previous_guid,
            new_guid: outcome.new_guid,
            current_guid: outcome.current_guid,
            warnings: outcome.warnings,
            message: outcome.message,
            error: None,
            error_code: None,
            hmac_sha256: String::new(),
        }
    }

    fn failure(request_id: &str, code: Option<String>, message: String) -> Self {
        Self {
            schema_version: HELPER_SCHEMA_VERSION,
            request_id: request_id.to_string(),
            success: false,
            status: None,
            previous_guid: String::new(),
            new_guid: String::new(),
            current_guid: None,
            warnings: Vec::new(),
            message: String::new(),
            error: Some(message),
            error_code: code,
            hmac_sha256: String::new(),
        }
    }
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

fn parse_response_bytes(
    bytes: &[u8],
    request_id: &str,
    key: &IntegrityKey,
) -> Result<TransactionOutcome, BackupError> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| BackupError::HelperProtocol(format!("提权响应格式无效: {error}")))?;
    if value
        .get("preVerificationFailure")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let detail = value
            .get("error")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("提权助手启动校验失败，未执行任何写入");
        return Err(BackupError::HelperBusiness(
            "helperProtocol".into(),
            detail.to_string(),
        ));
    }

    let response: HelperResponse = serde_json::from_value(value)
        .map_err(|error| BackupError::HelperProtocol(format!("提权响应字段无效: {error}")))?;
    if response.request_id != request_id {
        return Err(BackupError::HelperProtocol("提权响应与请求不匹配".into()));
    }
    verify_response(&response, key)?;

    if let Some(code) = response.error_code.filter(|code| !code.trim().is_empty()) {
        let message = response
            .error
            .or_else(|| (!response.message.is_empty()).then(|| response.message.clone()))
            .unwrap_or_else(|| "提权助手未能完成操作".into());
        return Err(BackupError::HelperBusiness(code, message));
    }
    if let Some(error) = response.error {
        return Err(BackupError::HelperProtocol(error));
    }
    if !response.success && response.status.is_none() {
        return Err(BackupError::HelperProtocol("提权助手执行失败".into()));
    }

    let status = response.status.unwrap_or(TransactionStatus::Interrupted);
    Ok(TransactionOutcome {
        success: response.success,
        status,
        previous_guid: response.previous_guid,
        new_guid: response.new_guid,
        current_guid: response.current_guid,
        pre_backup: None,
        post_backup: None,
        warnings: response.warnings,
        message: response.message,
    })
}

fn cancel_marker_path(request_path: &Path) -> Option<PathBuf> {
    let stem = request_path.file_stem()?.to_str()?;
    Some(request_path.parent()?.join(format!("{stem}.cancel")))
}

/// Parent-side entry point: create a signed one-shot request, show UAC for the
/// narrow helper mode, and wait for its signed result without blocking the UI thread.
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
    let child = match crate::platform::permissions::run_elevated_helper(&request_path) {
        Ok(child) => child,
        Err(error) => {
            let _ = fs::remove_file(&request_path);
            return Err(error);
        }
    };

    let deadline = Instant::now() + RESPONSE_TIMEOUT;
    loop {
        if response_path.exists() {
            let bytes = fs::read(&response_path).map_err(|error| {
                BackupError::HelperProtocol(format!("读取提权响应失败: {error}"))
            })?;
            let _ = fs::remove_file(&request_path);
            let _ = fs::remove_file(&response_path);
            if let Some(cancel) = cancel_marker_path(&request_path) {
                let _ = fs::remove_file(cancel);
            }
            return parse_response_bytes(&bytes, &request_id, service.integrity_key());
        }
        if let Some(exit_code) = child.try_wait()? {
            // 子进程退出后最后再确认一次响应文件，避免退出与落盘交错过早误报。
            if response_path.exists() {
                continue;
            }
            let _ = fs::remove_file(&request_path);
            return Err(BackupError::HelperBusiness(
                "helperProtocol".into(),
                format!(
                    "提权助手提前退出（退出码 {exit_code}）且未返回响应，请刷新当前机器码确认状态"
                ),
            ));
        }
        if Instant::now() >= deadline {
            // 写入取消标记而非仅删除请求，阻止用户在 UAC 上迟到点击「是」触发孤儿写入。
            if let Some(cancel) = cancel_marker_path(&request_path) {
                let _ =
                    atomic_write_json(&cancel, &serde_json::json!({ "cancelledAt": now_millis() }));
            }
            return Err(BackupError::HelperBusiness(
                "helperProtocol".into(),
                "等待管理员提权助手响应超时，已标记取消该请求；若刚点击允许请刷新机器码确认状态"
                    .into(),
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
    handle_request_with_registry(request_path, default_registry())
}

fn response_path_for(request_path: &Path) -> Option<PathBuf> {
    let stem = request_path.file_stem()?.to_str()?;
    if stem.is_empty() || stem == "." || stem == ".." {
        return None;
    }
    Some(request_path.parent()?.join(format!("{stem}.response.json")))
}

fn write_pre_verification_marker(
    request_path: &Path,
    request_id: &str,
    message: &str,
) -> Result<(), BackupError> {
    let Some(response_path) = response_path_for(request_path) else {
        return Ok(());
    };
    let marker = serde_json::json!({
        "schemaVersion": HELPER_SCHEMA_VERSION,
        "requestId": request_id,
        "success": false,
        "preVerificationFailure": true,
        "errorCode": "helperProtocol",
        "error": message,
    });
    atomic_write_json(&response_path, &marker)
}

fn write_signed_failure(
    response_path: &Path,
    request_path: &Path,
    request_id: &str,
    code: &str,
    message: &str,
    key: &IntegrityKey,
) -> Result<(), BackupError> {
    let response = HelperResponse::failure(request_id, Some(code.to_string()), message.to_string());
    let signed = sign_response(response, key)?;
    if let Err(error) = atomic_write_json(response_path, &signed) {
        let _ = write_pre_verification_marker(
            request_path,
            request_id,
            "提权助手未能写入签名响应，已中止且未执行写入",
        );
        return Err(error);
    }
    Ok(())
}

fn handle_request_with_registry(
    request_path: &Path,
    registry: Arc<dyn RegistryBackend>,
) -> Result<(), BackupError> {
    let response_path = response_path_for(request_path);
    let stem_id = request_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| is_safe_id(stem))
        .unwrap_or("unknown_request");

    let bytes = match fs::read(request_path) {
        Ok(bytes) => bytes,
        Err(_) => {
            write_pre_verification_marker(
                request_path,
                stem_id,
                "提权请求文件不可读或已被取消，未执行任何写入",
            )?;
            return Ok(());
        }
    };
    let request: HelperRequest = match serde_json::from_slice(&bytes) {
        Ok(request) => request,
        Err(_) => {
            write_pre_verification_marker(
                request_path,
                stem_id,
                "提权请求格式无效，未执行任何写入",
            )?;
            return Ok(());
        }
    };
    let request_id = if is_safe_id(&request.request_id) {
        request.request_id.as_str()
    } else {
        stem_id
    };

    let data_dir = match validate_data_dir(Path::new(&request.data_dir)) {
        Ok(data_dir) => data_dir,
        Err(_) => {
            write_pre_verification_marker(
                request_path,
                request_id,
                "提权数据目录不受信任，未执行任何写入",
            )?;
            return Ok(());
        }
    };
    let canonical_parent = request_path
        .parent()
        .map(fs::canonicalize)
        .transpose()
        .map_err(|_| BackupError::HelperProtocol("无法解析请求目录".into()))?;
    let Some(canonical_parent) = canonical_parent else {
        write_pre_verification_marker(
            request_path,
            request_id,
            "提权请求路径无效，未执行任何写入",
        )?;
        return Ok(());
    };
    if canonical_parent != request_dir(&data_dir) {
        write_pre_verification_marker(
            request_path,
            request_id,
            "提权请求文件不在受信任目录，未执行任何写入",
        )?;
        return Ok(());
    }

    let paths = DataPaths::at(data_dir.clone());
    let key = match IntegrityKey::load_existing(&paths.integrity_key()) {
        Ok(key) => key,
        Err(_) => {
            write_pre_verification_marker(
                request_path,
                request_id,
                "完整性密钥不可用，提权助手启动校验失败，未执行任何写入",
            )?;
            return Ok(());
        }
    };
    let Some(response_path) = response_path else {
        return Err(BackupError::HelperProtocol("提权响应路径无效".into()));
    };

    if is_cancelled(request_path) {
        write_signed_failure(
            &response_path,
            request_path,
            request_id,
            "elevationCancelled",
            "已取消管理员提权，未执行任何修改",
            &key,
        )?;
        let _ = fs::remove_file(request_path);
        if let Some(cancel) = cancel_marker_path(request_path) {
            let _ = fs::remove_file(cancel);
        }
        return Ok(());
    }

    if let Err(error) = verify_request(&request, &key) {
        write_signed_failure(
            &response_path,
            request_path,
            request_id,
            error.kind(),
            &helper_failure_message(&error),
            &key,
        )?;
        let _ = fs::remove_file(request_path);
        return Ok(());
    }

    let service = MachineIdService::new(registry, paths, key.clone());
    process_request(&service, &request, request_path, &key)
}

fn process_request(
    service: &MachineIdService,
    request: &HelperRequest,
    request_path: &Path,
    key: &IntegrityKey,
) -> Result<(), BackupError> {
    let data_dir = service.data_paths().root.clone();
    let response_path =
        request_dir(&data_dir).join(format!("{}.response.json", request.request_id));
    if is_cancelled(request_path) {
        write_signed_failure(
            &response_path,
            request_path,
            &request.request_id,
            "elevationCancelled",
            "已取消管理员提权，未执行任何修改",
            key,
        )?;
        let _ = fs::remove_file(request_path);
        if let Some(cancel) = cancel_marker_path(request_path) {
            let _ = fs::remove_file(cancel);
        }
        return Ok(());
    }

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
        Ok(outcome) => HelperResponse::from_outcome(&request.request_id, outcome),
        Err(error) => HelperResponse::failure(
            &request.request_id,
            Some(error.kind().to_string()),
            error.user_message(),
        ),
    };
    let signed = sign_response(response, key)?;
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
            error_code: None,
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

    const A_UPPER: &str = "550E8400-E29B-41D4-A716-446655440000";

    #[test]
    fn process_request_error_preserves_business_code_and_message() {
        let dir = TempDir::new().unwrap();
        let data_dir = dir.path().join("MachineID-Manage").join("data");
        let dir_handle = request_dir(&data_dir);
        fs::create_dir_all(&dir_handle).unwrap();
        let canonical = validate_data_dir(&data_dir).unwrap();
        let key = IntegrityKey::test_key();
        let registry = Arc::new(FakeRegistry::new(Some(A_UPPER)));
        let service = MachineIdService::new(
            registry.clone(),
            DataPaths::at(data_dir.clone()),
            key.clone(),
        );
        let request = sign_request(
            HelperRequest {
                schema_version: HELPER_SCHEMA_VERSION,
                request_id: "helper_business_err".into(),
                kind: OperationKind::Replace,
                target_guid: Some(A_UPPER.into()),
                backup_id: None,
                description: None,
                data_dir: canonical.to_string_lossy().into_owned(),
                expires_at: now_millis() + REQUEST_TTL_MS,
                hmac_sha256: String::new(),
            },
            &key,
        )
        .unwrap();
        let request_path = dir_handle.join("helper_business_err.json");
        atomic_write_json(&request_path, &request).unwrap();

        process_request(&service, &request, &request_path, &key).unwrap();
        let response_path = dir_handle.join("helper_business_err.response.json");
        let bytes = fs::read(&response_path).unwrap();
        let response: HelperResponse = serde_json::from_slice(&bytes).unwrap();
        verify_response(&response, &key).unwrap();
        assert!(!response.success);
        assert_eq!(response.error_code.as_deref(), Some("targetSameAsCurrent"));
        assert_eq!(response.error.as_deref(), Some("目标机器码与当前值相同"));
        assert_eq!(
            registry.current(),
            Some(crate::model::RawRegistryValue::from_guid(A_UPPER))
        );

        let err = parse_response_bytes(&bytes, &request.request_id, &key).unwrap_err();
        let command_error = crate::model::CommandError::from(err);
        assert_eq!(command_error.code, "targetSameAsCurrent");
        assert_eq!(command_error.message, "目标机器码与当前值相同");
    }

    #[test]
    fn helper_early_validation_failure_writes_response_and_does_not_execute() {
        let dir = TempDir::new().unwrap();
        let data_dir = dir.path().join("MachineID-Manage").join("data");
        let paths = DataPaths::at(data_dir.clone());
        paths.ensure().unwrap();
        let (key, _) = IntegrityKey::load_or_create(&paths.integrity_key()).unwrap();
        let canonical = validate_data_dir(&data_dir).unwrap();
        let registry = Arc::new(FakeRegistry::new(Some(A)));

        // 1) 过期请求：可信目录 + 可信 key，写签名失败响应。
        let mut expired = signed_request(OperationKind::Replace, &canonical, "helper_exp_handle");
        expired.expires_at = 0;
        expired = sign_request(expired, &key).unwrap();
        let expired_path = request_dir(&canonical).join("helper_exp_handle.json");
        atomic_write_json(&expired_path, &expired).unwrap();
        let _ = handle_request_with_registry(&expired_path, registry.clone());
        let expired_resp_path = request_dir(&canonical).join("helper_exp_handle.response.json");
        assert!(expired_resp_path.exists(), "过期请求必须立即写出响应文件");
        let resp_bytes = fs::read(&expired_resp_path).unwrap();
        let signed_resp: HelperResponse = serde_json::from_slice(&resp_bytes).unwrap();
        verify_response(&signed_resp, &key).unwrap();
        assert!(!signed_resp.success);
        assert!(signed_resp.error_code.is_some());
        assert!(parse_response_bytes(&resp_bytes, "helper_exp_handle", &key).is_err());

        // 2) 非受信数据目录：也必须尽快写出失败标记响应且不执行写入。
        let arbitrary = dir.path().join("arbitrary");
        fs::create_dir_all(&arbitrary).unwrap();
        let mut untrusted = signed_request(
            OperationKind::Replace,
            &arbitrary,
            "helper_untrusted_handle",
        );
        untrusted = sign_request(untrusted, &key).unwrap();
        let untrusted_dir = dir.path().join("untrusted-requests");
        fs::create_dir_all(&untrusted_dir).unwrap();
        let untrusted_path = untrusted_dir.join("helper_untrusted_handle.json");
        atomic_write_json(&untrusted_path, &untrusted).unwrap();
        let _ = handle_request_with_registry(&untrusted_path, registry.clone());
        let untrusted_resp = untrusted_dir.join("helper_untrusted_handle.response.json");
        assert!(
            untrusted_resp.exists(),
            "不受信目录请求也必须立即留下可读取的失败响应"
        );
        let untrusted_bytes = fs::read(&untrusted_resp).unwrap();
        assert!(parse_response_bytes(&untrusted_bytes, "helper_untrusted_handle", &key).is_err());
        assert_eq!(
            registry.current(),
            Some(crate::model::RawRegistryValue::from_guid(A))
        );
    }

    #[test]
    fn cancel_marker_prevents_orphan_helper_execution() {
        let dir = TempDir::new().unwrap();
        let data_dir = dir.path().join("MachineID-Manage").join("data");
        let paths = DataPaths::at(data_dir.clone());
        paths.ensure().unwrap();
        let (key, _) = IntegrityKey::load_or_create(&paths.integrity_key()).unwrap();
        let canonical = validate_data_dir(&data_dir).unwrap();
        let registry = Arc::new(FakeRegistry::new(Some(A)));

        let request = signed_request(OperationKind::Replace, &canonical, "helper_cancelled");
        verify_request(&request, &key).unwrap_or(());
        let request = sign_request(request, &key).unwrap();
        let request_path = request_dir(&canonical).join("helper_cancelled.json");
        atomic_write_json(&request_path, &request).unwrap();
        let cancel_path = request_dir(&canonical).join("helper_cancelled.cancel");
        fs::write(&cancel_path, b"cancelled").unwrap();

        let _ = handle_request_with_registry(&request_path, registry.clone());
        let response_path = request_dir(&canonical).join("helper_cancelled.response.json");
        assert!(response_path.exists(), "取消标记命中后必须写失败响应");
        assert!(
            parse_response_bytes(&fs::read(&response_path).unwrap(), "helper_cancelled", &key)
                .is_err()
        );
        assert_eq!(
            registry.current(),
            Some(crate::model::RawRegistryValue::from_guid(A))
        );
    }

    #[test]
    fn helper_rolled_back_outcome_stays_ok_outcome_in_parent() {
        let dir = TempDir::new().unwrap();
        let data_dir = dir.path().join("MachineID-Manage").join("data");
        let dir_handle = request_dir(&data_dir);
        fs::create_dir_all(&dir_handle).unwrap();
        let canonical = validate_data_dir(&data_dir).unwrap();
        let key = IntegrityKey::test_key();
        let registry = Arc::new(FakeRegistry::new(Some(A)));
        registry.script([crate::registry::fake::FakeWrite::Error]);
        let service = MachineIdService::new(registry, DataPaths::at(data_dir), key.clone());
        let request = signed_request(OperationKind::Replace, &canonical, "helper_rb_outcome");
        let request_path = dir_handle.join("helper_rb_outcome.json");
        atomic_write_json(&request_path, &request).unwrap();
        process_request(&service, &request, &request_path, &key).unwrap();
        let response_path = dir_handle.join("helper_rb_outcome.response.json");
        let bytes = fs::read(&response_path).unwrap();
        let outcome = parse_response_bytes(&bytes, &request.request_id, &key)
            .expect("rolledBack outcome must stay Ok(TransactionOutcome)");
        assert!(!outcome.success);
        assert_eq!(outcome.status, TransactionStatus::RolledBack);
    }
}

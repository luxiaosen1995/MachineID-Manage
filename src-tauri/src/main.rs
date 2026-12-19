#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;

use serde::Serialize;
use tracing::{error, info, warn};

use crate::machine_id::{service, BackupError};
use crate::model::{
    BackupListItem, PendingPreview, RecoveryReport, TransactionOutcome, TransactionStatus,
};
use crate::platform::permissions::{
    check_admin_permissions, check_restart_state, request_elevation, RestartResult,
};
use crate::storage::{ExportResult, ImportResult};

mod machine_id;
mod model;
mod platform;
mod registry;
mod storage;

fn sanitize_error_for_user(error: &BackupError) -> String {
    match error {
        BackupError::InsufficientPermissions => {
            "权限不足，需要管理员权限才能执行此操作".to_string()
        }
        BackupError::InvalidGuidFormat(_) => "GUID 格式无效，请检查输入".to_string(),
        BackupError::NotFound => "未找到 MachineGuid，系统可能尚未初始化".to_string(),
        BackupError::BackupNotFound(_) => "指定的备份不存在".to_string(),
        BackupError::RegistryWriteError(_) => "注册表写入失败，请检查权限或系统状态".to_string(),
        BackupError::RegistryError(_) => "注册表读取失败，请检查系统状态".to_string(),
        BackupError::StorageError(_) => {
            "存储操作失败，请检查磁盘空间和当前用户数据目录权限".to_string()
        }
        BackupError::InvalidBackup(_) => "备份无效或已损坏，已拒绝该操作".to_string(),
        BackupError::UnsupportedOriginal(_) => {
            "当前 MachineGuid 不是标准 REG_SZ 格式，无法安全替换".to_string()
        }
        BackupError::TargetSameAsCurrent => "目标机器码与当前值相同".to_string(),
        BackupError::SourceChanged => {
            "检测到 MachineGuid 已被其他程序修改，操作已中止且未覆盖".to_string()
        }
        BackupError::PreviewExpired => "生成的 GUID 预览已过期，请重新生成".to_string(),
        BackupError::PreviewNotFound => "预览不存在或已被使用，请重新生成".to_string(),
        BackupError::OperationBusy => "另一个机器码操作正在进行，请稍后重试".to_string(),
        BackupError::PendingRecovery(_) => {
            "检测到未完成或状态不一致的操作，请先处理恢复提示".to_string()
        }
        BackupError::LastSafetyBackup => {
            "这是当前机器码最后一份安全备份，请确认后再删除或先导出".to_string()
        }
        BackupError::UnsupportedPlatform => "当前操作系统不支持此功能".to_string(),
    }
}

fn command_error(error: BackupError) -> String {
    warn!("机器码命令失败: {}（{}）", error, error.kind());
    sanitize_error_for_user(&error)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadMachineIdResponse {
    success: bool,
    guid: String,
    source: String,
}

#[tauri::command]
fn read_machine_id() -> Result<ReadMachineIdResponse, String> {
    info!("读取机器码");
    let (guid, source) = service()
        .map_err(command_error)?
        .read_current_guid()
        .map_err(command_error)?;
    Ok(ReadMachineIdResponse {
        success: true,
        guid,
        source,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupResponse {
    success: bool,
    backup: Option<BackupListItem>,
}

#[tauri::command]
fn backup_machine_guid(description: Option<String>) -> Result<BackupResponse, String> {
    info!("创建手动机器码备份");
    let backup = service()
        .map_err(command_error)?
        .create_manual_backup(description)
        .map_err(command_error)?;
    Ok(BackupResponse {
        success: true,
        backup: Some(backup),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupListResponse {
    success: bool,
    backups: Vec<BackupListItem>,
    count: usize,
}

#[tauri::command]
fn list_backups() -> Result<BackupListResponse, String> {
    info!("获取备份列表");
    let backups = service()
        .map_err(command_error)?
        .list_backups()
        .map_err(command_error)?;
    Ok(BackupListResponse {
        success: true,
        count: backups.len(),
        backups,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActionResponse {
    success: bool,
}

#[tauri::command]
fn delete_backup_by_id(id: String, confirm_last: bool) -> Result<ActionResponse, String> {
    info!("删除备份: {}", id);
    service()
        .map_err(command_error)?
        .delete_backup(&id, confirm_last)
        .map_err(command_error)?;
    Ok(ActionResponse { success: true })
}

#[tauri::command]
fn clear_all_backups(confirm_last: bool) -> Result<ActionResponse, String> {
    info!("清空所有备份");
    service()
        .map_err(command_error)?
        .clear_all_backups(confirm_last)
        .map_err(command_error)?;
    Ok(ActionResponse { success: true })
}

#[tauri::command]
fn update_backup_description_command(
    id: String,
    description: Option<String>,
) -> Result<BackupResponse, String> {
    info!("更新备份描述: {}", id);
    let backup = service()
        .map_err(command_error)?
        .update_backup_description(&id, description)
        .map_err(command_error)?;
    Ok(BackupResponse {
        success: true,
        backup: Some(backup),
    })
}

#[tauri::command]
fn write_machine_guid_command(
    new_guid: String,
    description: Option<String>,
) -> Result<TransactionOutcome, String> {
    info!("请求替换机器码");
    service()
        .map_err(command_error)?
        .write_machine_guid(&new_guid, description)
        .map_err(command_error)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewGuidResponse {
    success: bool,
    preview_id: String,
    guid: String,
    expires_at: u64,
}

#[tauri::command]
fn preview_random_guid_command() -> Result<PreviewGuidResponse, String> {
    let preview: PendingPreview = service()
        .map_err(command_error)?
        .preview_random_guid()
        .map_err(command_error)?;
    Ok(PreviewGuidResponse {
        success: true,
        preview_id: preview.preview_id,
        guid: preview.guid,
        expires_at: preview.expires_at,
    })
}

#[tauri::command]
fn generate_random_guid_command(
    preview_id: String,
    description: Option<String>,
) -> Result<TransactionOutcome, String> {
    info!("提交已预览的随机 GUID");
    service()
        .map_err(command_error)?
        .generate_from_preview(&preview_id, description)
        .map_err(command_error)
}

#[tauri::command]
fn restore_backup_by_id_command(id: String) -> Result<TransactionOutcome, String> {
    info!("恢复备份: {}", id);
    service()
        .map_err(command_error)?
        .restore_backup(&id)
        .map_err(command_error)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PermissionCheckResponse {
    success: bool,
    has_permission: bool,
    method: String,
    error_type: Option<String>,
    error_message: Option<String>,
    debug_info: Option<String>,
}

#[tauri::command]
fn check_permission_command() -> Result<PermissionCheckResponse, String> {
    let result = check_admin_permissions();
    info!(
        "权限检查: has_permission={}, method={}, check_success={}",
        result.has_permission, result.method, result.check_success
    );
    Ok(PermissionCheckResponse {
        success: result.check_success,
        has_permission: result.has_permission,
        method: result.method,
        error_type: result.error_type,
        error_message: result.error_message,
        debug_info: result.debug_info,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestartAsAdminResponse {
    success: bool,
    message: String,
    platform: String,
    error: Option<String>,
}

#[tauri::command]
fn restart_as_admin_command() -> Result<RestartAsAdminResponse, String> {
    info!("收到以管理员权限重启请求");
    match request_elevation() {
        Ok(RestartResult {
            success,
            message,
            platform,
        }) => Ok(RestartAsAdminResponse {
            success,
            message,
            platform,
            error: None,
        }),
        Err(error) => {
            let error_msg = error.to_string();
            error!("重启请求失败: {}", error_msg);
            Ok(RestartAsAdminResponse {
                success: false,
                message: "重启失败".to_string(),
                platform: std::env::consts::OS.to_string(),
                error: Some(error_msg),
            })
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestartStateResponse {
    was_restarted: bool,
    timestamp: Option<u64>,
    platform: Option<String>,
}

#[tauri::command]
fn check_restart_state_command() -> Result<RestartStateResponse, String> {
    match check_restart_state() {
        Some(state) => Ok(RestartStateResponse {
            was_restarted: state
                .get("was_restarted")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            timestamp: state.get("timestamp").and_then(|value| value.as_u64()),
            platform: state
                .get("platform")
                .and_then(|value| value.as_str())
                .map(str::to_string),
        }),
        None => Ok(RestartStateResponse {
            was_restarted: false,
            timestamp: None,
            platform: None,
        }),
    }
}

#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
fn get_recovery_status_command() -> Result<Option<RecoveryReport>, String> {
    let app = service().map_err(command_error)?;
    if let Some(report) = app.recover_pending().map_err(command_error)? {
        return Ok(Some(report));
    }
    app.read_recovery_report().map_err(command_error)
}

#[tauri::command]
fn acknowledge_recovery_command() -> Result<ActionResponse, String> {
    service()
        .map_err(command_error)?
        .acknowledge_recovery()
        .map_err(command_error)?;
    Ok(ActionResponse { success: true })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportResponse {
    success: bool,
    path: String,
    count: usize,
    sha256: String,
}

#[tauri::command]
fn export_backups_command(path: String) -> Result<ExportResponse, String> {
    let ExportResult {
        path,
        count,
        sha256,
    } = service()
        .map_err(command_error)?
        .export_backups(Path::new(&path))
        .map_err(command_error)?;
    Ok(ExportResponse {
        success: true,
        path,
        count,
        sha256,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportResponse {
    success: bool,
    path: String,
    imported: usize,
    skipped: usize,
}

#[tauri::command]
fn import_backups_command(path: String) -> Result<ImportResponse, String> {
    let ImportResult {
        path,
        imported,
        skipped,
    } = service()
        .map_err(command_error)?
        .import_backups(Path::new(&path))
        .map_err(command_error)?;
    Ok(ImportResponse {
        success: true,
        path,
        imported,
        skipped,
    })
}

fn run_cli_restore(record_id: &str) -> i32 {
    match service().and_then(|app| app.restore_backup(record_id)) {
        Ok(outcome) => {
            println!("status: {:?}", outcome.status);
            println!("message: {}", outcome.message);
            if outcome.success && outcome.status == TransactionStatus::Committed {
                0
            } else {
                2
            }
        }
        Err(error) => {
            eprintln!("恢复失败: {}", error);
            1
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--restore") {
        let Some(record_id) = args.get(2) else {
            eprintln!("用法: MachineID-Manage --restore <backup-record-id>");
            std::process::exit(64);
        };
        let code = run_cli_restore(record_id);
        std::process::exit(code);
    }

    info!("MachineID-Manage v{} 启动", env!("CARGO_PKG_VERSION"));
    if let Some(state) = check_restart_state() {
        info!("检测到上一次提权重启状态: {:?}", state);
    }
    if let Err(error) = service().and_then(|app| app.recover_pending()) {
        warn!("启动恢复检查失败: {}", error);
    } else if let Ok(Some(report)) = service().and_then(|app| app.read_recovery_report()) {
        if report.status == TransactionStatus::Inconsistent {
            warn!("发现未解决的不一致操作: {}", report.message);
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            read_machine_id,
            backup_machine_guid,
            list_backups,
            delete_backup_by_id,
            clear_all_backups,
            update_backup_description_command,
            write_machine_guid_command,
            preview_random_guid_command,
            generate_random_guid_command,
            restore_backup_by_id_command,
            check_permission_command,
            restart_as_admin_command,
            check_restart_state_command,
            get_app_version,
            get_recovery_status_command,
            acknowledge_recovery_command,
            export_backups_command,
            import_backups_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_errors_do_not_leak_internal_paths() {
        let error = BackupError::StorageError("C:\\secret\\file: denied".into());
        let message = sanitize_error_for_user(&error);
        assert!(!message.contains("secret"));
        assert!(message.contains("存储操作失败"));
    }

    #[test]
    fn unsupported_original_has_explicit_message() {
        let error = BackupError::UnsupportedOriginal("binary".into());
        assert_eq!(
            sanitize_error_for_user(&error),
            "当前 MachineGuid 不是标准 REG_SZ 格式，无法安全替换"
        );
    }
}

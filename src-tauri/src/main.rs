#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;

use serde::Serialize;
use tracing::{info, warn};

use crate::machine_id::{service, BackupError};
use crate::model::{
    BackupListItem, PendingPreview, RecoveryReport, TransactionOutcome, TransactionStatus,
};
use crate::platform::permissions::check_admin_permissions;
use crate::storage::{ExportResult, ImportResult};

mod helper;
mod integrity;
mod machine_id;
mod model;
mod platform;
mod registry;
mod storage;

fn sanitize_error_for_user(error: &BackupError) -> String {
    error.user_message()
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
    print_cli_outcome(
        service().and_then(|app| app.restore_backup(record_id)),
        "恢复",
    )
}

fn print_cli_outcome(result: Result<TransactionOutcome, BackupError>, action: &str) -> i32 {
    match result {
        Ok(outcome) => {
            println!("status: {:?}", outcome.status);
            println!("previousGuid: {}", outcome.previous_guid);
            println!("newGuid: {}", outcome.new_guid);
            println!("message: {}", outcome.message);
            for warning in &outcome.warnings {
                println!("warning: {warning}");
            }
            if outcome.success && outcome.status == TransactionStatus::Committed {
                0
            } else {
                2
            }
        }
        Err(error) => {
            eprintln!("{action}失败: {}", error);
            eprintln!("userMessage: {}", error.user_message());
            1
        }
    }
}

fn run_cli_backup(description: Option<String>) -> i32 {
    match service().and_then(|app| app.create_manual_backup(description)) {
        Ok(item) => {
            println!("backupId: {}", item.record.id);
            println!("guid: {}", item.record.guid);
            println!("sha256: {}", item.record.sha256);
            0
        }
        Err(error) => {
            eprintln!("备份失败: {}", error);
            1
        }
    }
}

fn run_cli_replace(guid: &str, description: Option<String>) -> i32 {
    print_cli_outcome(
        service().and_then(|app| app.write_machine_guid(guid, description)),
        "替换",
    )
}

fn run_cli_generate(description: Option<String>) -> i32 {
    let result = service().and_then(|app| {
        let preview = app.preview_random_guid()?;
        app.generate_from_preview(&preview.preview_id, description)
    });
    print_cli_outcome(result, "随机生成")
}

fn print_cli_usage() {
    eprintln!(
        "用法:\n  MachineID-Manage --restore <备份记录 ID>\n  MachineID-Manage --backup [描述]\n  MachineID-Manage --replace <GUID> [描述]\n  MachineID-Manage --generate [描述]"
    );
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--elevated-helper") {
        let Some(request_path) = args.get(2) else {
            eprintln!("缺少提权请求文件");
            std::process::exit(64);
        };
        let code = helper::run_helper_from_path(Path::new(request_path));
        std::process::exit(code);
    }

    match args.get(1).map(String::as_str) {
        Some("--restore") => {
            let Some(record_id) = args.get(2) else {
                print_cli_usage();
                std::process::exit(64);
            };
            std::process::exit(run_cli_restore(record_id));
        }
        Some("--backup") => {
            std::process::exit(run_cli_backup(args.get(2).cloned()));
        }
        Some("--replace") => {
            let Some(guid) = args.get(2) else {
                print_cli_usage();
                std::process::exit(64);
            };
            std::process::exit(run_cli_replace(guid, args.get(3).cloned()));
        }
        Some("--generate") => {
            std::process::exit(run_cli_generate(args.get(2).cloned()));
        }
        Some("--help" | "-h") => {
            print_cli_usage();
            std::process::exit(0);
        }
        _ => {}
    }

    info!("MachineID-Manage v{} 启动", env!("CARGO_PKG_VERSION"));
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

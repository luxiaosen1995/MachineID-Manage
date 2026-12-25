#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;

use serde::Serialize;
use tracing::{info, warn};

use crate::machine_id::{service, BackupError};
use crate::model::{
    BackupListItem, CommandError, PendingPreview, RecoveryReport, TransactionOutcome,
    TransactionStatus,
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

fn command_error(error: BackupError) -> CommandError {
    warn!("机器码命令失败: {}（{}）", error, error.kind());
    CommandError::from(error)
}

/// 在 Tauri 阻塞线程池执行注册表/磁盘/UAC 轮询，避免阻塞 WebView 主线程。
async fn run_blocking<T, F>(work: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, BackupError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| CommandError::internal(format!("后台任务异常结束: {error}")))?
        .map_err(command_error)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadMachineIdResponse {
    success: bool,
    guid: String,
    source: String,
}

#[tauri::command]
async fn read_machine_id() -> Result<ReadMachineIdResponse, CommandError> {
    run_blocking(|| {
        info!("读取机器码");
        let (guid, source) = service()?.read_current_guid()?;
        Ok(ReadMachineIdResponse {
            success: true,
            guid,
            source,
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupResponse {
    success: bool,
    backup: Option<BackupListItem>,
}

#[tauri::command]
async fn backup_machine_guid(description: Option<String>) -> Result<BackupResponse, CommandError> {
    run_blocking(move || {
        info!("创建手动机器码备份");
        let backup = service()?.create_manual_backup(description)?;
        Ok(BackupResponse {
            success: true,
            backup: Some(backup),
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupListResponse {
    success: bool,
    backups: Vec<BackupListItem>,
    count: usize,
}

#[tauri::command]
async fn list_backups() -> Result<BackupListResponse, CommandError> {
    run_blocking(|| {
        info!("获取备份列表");
        let backups = service()?.list_backups()?;
        Ok(BackupListResponse {
            count: backups.len(),
            backups,
            success: true,
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActionResponse {
    success: bool,
}

#[tauri::command]
async fn delete_backup_by_id(
    id: String,
    confirm_last: bool,
) -> Result<ActionResponse, CommandError> {
    run_blocking(move || {
        info!("删除备份: {}", id);
        service()?.delete_backup(&id, confirm_last)?;
        Ok(ActionResponse { success: true })
    })
    .await
}

#[tauri::command]
async fn clear_all_backups(confirm_last: bool) -> Result<ActionResponse, CommandError> {
    run_blocking(move || {
        info!("清空所有备份");
        service()?.clear_all_backups(confirm_last)?;
        Ok(ActionResponse { success: true })
    })
    .await
}

#[tauri::command]
async fn update_backup_description_command(
    id: String,
    description: Option<String>,
) -> Result<BackupResponse, CommandError> {
    run_blocking(move || {
        info!("更新备份描述: {}", id);
        let backup = service()?.update_backup_description(&id, description)?;
        Ok(BackupResponse {
            success: true,
            backup: Some(backup),
        })
    })
    .await
}

#[tauri::command]
async fn write_machine_guid_command(
    new_guid: String,
    description: Option<String>,
) -> Result<TransactionOutcome, CommandError> {
    run_blocking(move || {
        info!("请求替换机器码");
        service()?.write_machine_guid(&new_guid, description)
    })
    .await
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
async fn preview_random_guid_command() -> Result<PreviewGuidResponse, CommandError> {
    run_blocking(|| {
        let preview: PendingPreview = service()?.preview_random_guid()?;
        Ok(PreviewGuidResponse {
            success: true,
            preview_id: preview.preview_id,
            guid: preview.guid,
            expires_at: preview.expires_at,
        })
    })
    .await
}

#[tauri::command]
async fn generate_random_guid_command(
    preview_id: String,
    description: Option<String>,
) -> Result<TransactionOutcome, CommandError> {
    run_blocking(move || {
        info!("提交已预览的随机 GUID");
        service()?.generate_from_preview(&preview_id, description)
    })
    .await
}

#[tauri::command]
async fn restore_backup_by_id_command(id: String) -> Result<TransactionOutcome, CommandError> {
    run_blocking(move || {
        info!("恢复备份: {}", id);
        service()?.restore_backup(&id)
    })
    .await
}

#[tauri::command]
async fn recover_from_inconsistent_command(
    backup_id: String,
    expected_current_hex: Option<String>,
) -> Result<TransactionOutcome, CommandError> {
    run_blocking(move || {
        info!("人工授权恢复不一致操作: backup_id={}", backup_id);
        service()?.recover_from_inconsistent(&backup_id, expected_current_hex)
    })
    .await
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
async fn check_permission_command() -> Result<PermissionCheckResponse, CommandError> {
    run_blocking(|| {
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
    })
    .await
}

#[tauri::command]
async fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
async fn get_recovery_status_command() -> Result<Option<RecoveryReport>, CommandError> {
    run_blocking(|| {
        let app = service()?;
        if let Some(report) = app.recover_pending()? {
            return Ok(Some(report));
        }
        app.read_recovery_report()
    })
    .await
}

#[tauri::command]
async fn acknowledge_recovery_command() -> Result<ActionResponse, CommandError> {
    run_blocking(|| {
        service()?.acknowledge_recovery()?;
        Ok(ActionResponse { success: true })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportResponse {
    success: bool,
    path: String,
    count: usize,
    sha256: String,
    skipped_invalid_count: usize,
}

#[tauri::command]
async fn export_backups_command(path: String) -> Result<ExportResponse, CommandError> {
    run_blocking(move || {
        let ExportResult {
            path,
            count,
            sha256,
            skipped_invalid_count,
        } = service()?.export_backups(Path::new(&path))?;
        Ok(ExportResponse {
            success: true,
            path,
            count,
            sha256,
            skipped_invalid_count,
        })
    })
    .await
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
async fn import_backups_command(path: String) -> Result<ImportResponse, CommandError> {
    run_blocking(move || {
        let ImportResult {
            path,
            imported,
            skipped,
        } = service()?.import_backups(Path::new(&path))?;
        Ok(ImportResponse {
            success: true,
            path,
            imported,
            skipped,
        })
    })
    .await
}

fn run_cli_restore(record_id: &str) -> i32 {
    print_cli_outcome(
        service().and_then(|app| app.restore_backup(record_id)),
        "恢复",
    )
}

fn run_cli_restore_force(record_id: &str) -> i32 {
    print_cli_outcome(
        service().and_then(|app| app.recover_from_inconsistent(record_id, None)),
        "授权恢复",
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
            if matches!(error, BackupError::PendingRecovery(_)) {
                eprintln!("提示: 若已核对当前机器码现场并确认使用快照覆盖，可执行 --restore <备份记录 ID> --force-inconsistent");
            }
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

fn parse_restore_args(args: &[String]) -> Option<(String, bool)> {
    if args.first().map(String::as_str) != Some("--restore") {
        return None;
    }
    let mut record_id: Option<String> = None;
    let mut force_inconsistent = false;
    for arg in &args[1..] {
        if arg == "--force-inconsistent" {
            force_inconsistent = true;
        } else if record_id.is_none() && !arg.trim().is_empty() {
            record_id = Some(arg.clone());
        } else {
            return None;
        }
    }
    record_id.map(|id| (id, force_inconsistent))
}

fn write_cli_usage<W: std::io::Write>(writer: &mut W) -> std::io::Result<()> {
    writeln!(
        writer,
        "用法:\n  MachineID-Manage --restore <备份记录 ID>\n  MachineID-Manage --restore <备份记录 ID> --force-inconsistent  （Inconsistent 锁定时人工授权恢复）\n  MachineID-Manage --backup [描述]\n  MachineID-Manage --replace <GUID> [描述]\n  MachineID-Manage --generate [描述]\n  MachineID-Manage --help"
    )
}

fn print_cli_usage() {
    let mut stderr = std::io::stderr().lock();
    let _ = write_cli_usage(&mut stderr);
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
        Some("--restore") => match parse_restore_args(&args[1..]) {
            Some((record_id, true)) => std::process::exit(run_cli_restore_force(&record_id)),
            Some((record_id, false)) => std::process::exit(run_cli_restore(&record_id)),
            None => {
                print_cli_usage();
                std::process::exit(64);
            }
        },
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
            let mut stdout = std::io::stdout().lock();
            let _ = write_cli_usage(&mut stdout);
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
            recover_from_inconsistent_command,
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
        let message = CommandError::from(error).message;
        assert!(!message.contains("secret"));
        assert!(message.contains("存储操作失败"));
    }

    #[test]
    fn unsupported_original_has_explicit_message() {
        let error = BackupError::UnsupportedOriginal("binary".into());
        assert_eq!(
            CommandError::from(error).message,
            "当前 MachineGuid 不是标准 REG_SZ 格式，无法安全替换"
        );
    }

    #[test]
    fn cli_restore_force_flag_and_usage_contract() {
        assert_eq!(
            parse_restore_args(&["--restore".into(), "rec_1".into()]),
            Some(("rec_1".to_string(), false))
        );
        assert_eq!(
            parse_restore_args(&[
                "--restore".into(),
                "rec_1".into(),
                "--force-inconsistent".into(),
            ]),
            Some(("rec_1".to_string(), true))
        );
        assert_eq!(
            parse_restore_args(&["--restore".into(), "--force-inconsistent".into()]),
            None
        );

        let mut buf = Vec::new();
        write_cli_usage(&mut buf).unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("--restore <备份记录 ID> --force-inconsistent"));
    }

    #[test]
    fn async_commands_use_command_error_contract() {
        fn assert_outcome_future<F>(_: F)
        where
            F: std::future::Future<Output = Result<TransactionOutcome, CommandError>>,
        {
        }
        assert_outcome_future(write_machine_guid_command(
            "12345678-1234-4234-8234-123456789012".into(),
            None,
        ));
        assert_outcome_future(restore_backup_by_id_command("x".into()));
        assert_outcome_future(recover_from_inconsistent_command("x".into(), None));
        assert_outcome_future(generate_random_guid_command("p".into(), None));
        let version = tauri::async_runtime::block_on(get_app_version());
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
    }
}

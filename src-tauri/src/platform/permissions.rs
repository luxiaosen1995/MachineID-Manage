use crate::machine_id::BackupError;
use serde::Serialize;
use tracing::{info, warn};

/// 权限检查结果
#[derive(Debug, Clone, Serialize)]
pub struct PermissionCheckResult {
    /// 是否有管理员权限
    pub has_permission: bool,
    /// 检查是否成功
    pub check_success: bool,
    /// 使用的检测方法
    pub method: String,
    /// 错误类型（如果有）
    pub error_type: Option<String>,
    /// 错误信息（如果有）
    pub error_message: Option<String>,
    /// 详细错误信息（调试用）
    pub debug_info: Option<String>,
}

impl PermissionCheckResult {
    /// 创建成功的权限检查结果
    pub fn success(has_permission: bool, method: &str) -> Self {
        Self {
            has_permission,
            check_success: true,
            method: method.to_string(),
            error_type: None,
            error_message: None,
            debug_info: None,
        }
    }

    /// 创建失败的权限检查结果
    pub fn error(error_type: &str, error_message: &str, debug_info: Option<String>) -> Self {
        Self {
            has_permission: false,
            check_success: false,
            method: "error".to_string(),
            error_type: Some(error_type.to_string()),
            error_message: Some(error_message.to_string()),
            debug_info,
        }
    }
}

/// 检查是否以管理员身份运行
///
/// Windows: 使用注册表写入权限检测
/// macOS/Linux: 检查 uid 是否为 0
#[cfg(windows)]
pub fn check_admin_permissions() -> PermissionCheckResult {
    info!("开始检查管理员权限 (Windows)");

    // 方法1: 尝试打开注册表的写入权限
    let registry_check = check_registry_write_permission();

    // 如果注册表检测成功且有权限，直接返回
    if registry_check.has_permission {
        info!("权限检查通过: 具有注册表写入权限");
        return PermissionCheckResult::success(true, "registry_write");
    }

    // 如果注册表检测失败（不是权限问题），返回错误
    if !registry_check.check_success {
        warn!("权限检查失败: 无法访问注册表");
        return PermissionCheckResult::error(
            "registry_error",
            "无法访问注册表",
            registry_check.debug_info,
        );
    }

    // 注册表检测成功但没有权限，说明是普通用户
    info!("权限检查通过: 普通用户权限");
    PermissionCheckResult::success(false, "registry_write")
}

/// Windows: 检查注册表写入权限
#[cfg(windows)]
fn check_registry_write_permission() -> PermissionCheckResult {
    use winreg::enums::*;
    use winreg::RegKey;

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    match hklm.open_subkey_with_flags(crate::model::MACHINE_GUID_KEY, KEY_WRITE | KEY_WOW64_64KEY) {
        Ok(_) => PermissionCheckResult::success(true, "registry_write"),
        Err(e) => {
            let error_kind = e.kind();
            let debug_info = format!("Registry error: {:?}, kind: {:?}", e, error_kind);

            if error_kind == std::io::ErrorKind::PermissionDenied {
                // 权限被拒绝，说明是普通用户
                PermissionCheckResult::success(false, "registry_write")
            } else {
                // 其他错误（如注册表不存在等）
                PermissionCheckResult::error(
                    "registry_access_error",
                    &format!("注册表访问错误: {}", e),
                    Some(debug_info),
                )
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub fn check_admin_permissions() -> PermissionCheckResult {
    info!("开始检查管理员权限 (macOS)");
    let uid = unsafe { libc::getuid() };
    let has_permission = uid == 0;

    info!(
        "权限检查结果: has_permission={}, uid={}",
        has_permission, uid
    );

    PermissionCheckResult::success(
        has_permission,
        if has_permission {
            "root_user"
        } else {
            "non_root_user"
        },
    )
}

#[cfg(target_os = "linux")]
pub fn check_admin_permissions() -> PermissionCheckResult {
    info!("开始检查管理员权限 (Linux)");
    let uid = unsafe { libc::getuid() };
    let has_permission = uid == 0;

    info!(
        "权限检查结果: has_permission={}, uid={}",
        has_permission, uid
    );

    PermissionCheckResult::success(
        has_permission,
        if has_permission {
            "root_user"
        } else {
            "non_root_user"
        },
    )
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn check_admin_permissions() -> PermissionCheckResult {
    warn!("在不支持的操作系统上检查权限");
    PermissionCheckResult::error("unsupported_platform", "不支持的操作系统", None)
}

/// 已启动的提权助手进程句柄（SEE_MASK_NOCLOSEPROCESS），用于非阻塞监控提前退出。
#[cfg(windows)]
pub struct ElevatedProcess(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl ElevatedProcess {
    /// 非阻塞检查助手是否已退出；已退出时返回退出码。
    pub fn try_wait(&self) -> Result<Option<u32>, BackupError> {
        use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

        let status = unsafe { WaitForSingleObject(self.0, 0) };
        if status == WAIT_TIMEOUT {
            return Ok(None);
        }
        if status != WAIT_OBJECT_0 {
            return Err(BackupError::HelperProtocol(format!(
                "监控提权助手进程失败: {:?}",
                status.0
            )));
        }
        let mut exit_code = 0u32;
        unsafe { GetExitCodeProcess(self.0, &mut exit_code) }.map_err(|error| {
            BackupError::HelperProtocol(format!("读取提权助手退出码失败: {error}"))
        })?;
        Ok(Some(exit_code))
    }
}

#[cfg(windows)]
impl Drop for ElevatedProcess {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// 申请提升权限并以 ShellExecuteExW 启动提权助手，返回可监控的进程句柄。
#[cfg(windows)]
pub fn run_elevated_helper(request_path: &std::path::Path) -> Result<ElevatedProcess, BackupError> {
    use std::env;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

    let current_exe =
        env::current_exe().map_err(|error| BackupError::ElevationFailed(error.to_string()))?;
    let current_dir =
        env::current_dir().map_err(|error| BackupError::ElevationFailed(error.to_string()))?;
    let exe_wide: Vec<u16> = current_exe
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let dir_wide: Vec<u16> = current_dir
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let parameters = format!("--elevated-helper \"{}\"", request_path.to_string_lossy());
    let params_wide: Vec<u16> = OsStr::new(&parameters)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let runas_verb: Vec<u16> = OsStr::new("runas").encode_wide().chain(Some(0)).collect();

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND(0),
        lpVerb: PCWSTR(runas_verb.as_ptr()),
        lpFile: PCWSTR(exe_wide.as_ptr()),
        lpParameters: PCWSTR(params_wide.as_ptr()),
        lpDirectory: PCWSTR(dir_wide.as_ptr()),
        nShow: 0,
        ..Default::default()
    };

    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) if info.hProcess.0 != 0 => Ok(ElevatedProcess(info.hProcess)),
        Ok(()) => Err(BackupError::ElevationFailed(
            "ShellExecuteExW 未返回助手进程句柄".into(),
        )),
        Err(error) => {
            let raw = error.code().0 as u32;
            let win32 = if raw & 0xFFFF_0000 == 0x8007_0000 {
                raw & 0xFFFF
            } else {
                raw
            };
            if matches!(win32, 5 | 106 | 1223) {
                Err(BackupError::ElevationCancelled)
            } else {
                Err(BackupError::ElevationFailed(format!(
                    "ShellExecuteExW 错误码 {raw}"
                )))
            }
        }
    }
}

#[cfg(not(windows))]
pub struct ElevatedProcess;

#[cfg(not(windows))]
impl ElevatedProcess {
    pub fn try_wait(&self) -> Result<Option<u32>, BackupError> {
        Ok(None)
    }
}

#[cfg(not(windows))]
pub fn run_elevated_helper(
    _request_path: &std::path::Path,
) -> Result<ElevatedProcess, BackupError> {
    Err(BackupError::UnsupportedPlatform)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_permission_check_result_success() {
        let result = PermissionCheckResult::success(true, "test_method");
        assert!(result.has_permission);
        assert!(result.check_success);
        assert_eq!(result.method, "test_method");
        assert!(result.error_type.is_none());
    }

    #[test]
    fn test_permission_check_result_error() {
        let result =
            PermissionCheckResult::error("test_error", "test message", Some("debug".to_string()));
        assert!(!result.has_permission);
        assert!(!result.check_success);
        assert_eq!(result.error_type, Some("test_error".to_string()));
        assert_eq!(result.error_message, Some("test message".to_string()));
        assert_eq!(result.debug_info, Some("debug".to_string()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_macos_permission_check() {
        let result = check_admin_permissions();
        assert!(result.check_success);

        let uid = unsafe { libc::getuid() };
        let expected = uid == 0;
        assert_eq!(result.has_permission, expected);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_linux_permission_check() {
        let result = check_admin_permissions();
        assert!(result.check_success);

        let uid = unsafe { libc::getuid() };
        let expected = uid == 0;
        assert_eq!(result.has_permission, expected);
    }
}

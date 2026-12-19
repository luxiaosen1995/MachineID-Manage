use std::sync::Arc;

use crate::model::{BackupError, RawRegistryValue};

pub trait RegistryBackend: Send + Sync {
    fn read_raw(&self) -> Result<RawRegistryValue, BackupError>;
    fn check_write_access(&self) -> Result<(), BackupError>;
    fn write_raw(&self, value: &RawRegistryValue) -> Result<(), BackupError>;
}

pub fn default_registry() -> Arc<dyn RegistryBackend> {
    #[cfg(windows)]
    {
        Arc::new(WindowsRegistry)
    }
    #[cfg(not(windows))]
    {
        Arc::new(UnsupportedRegistry)
    }
}

#[cfg(windows)]
struct WindowsRegistry;

#[cfg(windows)]
impl RegistryBackend for WindowsRegistry {
    fn read_raw(&self) -> Result<RawRegistryValue, BackupError> {
        use winreg::enums::*;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let key = hklm
            .open_subkey_with_flags(crate::model::MACHINE_GUID_KEY, KEY_READ | KEY_WOW64_64KEY)
            .map_err(|error| BackupError::RegistryError(error.to_string()))?;

        match key.get_raw_value(crate::model::MACHINE_GUID_VALUE) {
            Ok(value) => Ok(RawRegistryValue::from_bytes(
                value.vtype as u32,
                value.bytes,
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(BackupError::NotFound)
            }
            Err(error) => Err(BackupError::RegistryError(error.to_string())),
        }
    }

    fn check_write_access(&self) -> Result<(), BackupError> {
        use winreg::enums::*;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        match hklm
            .open_subkey_with_flags(crate::model::MACHINE_GUID_KEY, KEY_WRITE | KEY_WOW64_64KEY)
        {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                Err(BackupError::InsufficientPermissions)
            }
            Err(error) => Err(BackupError::RegistryWriteError(error.to_string())),
        }
    }

    fn write_raw(&self, value: &RawRegistryValue) -> Result<(), BackupError> {
        use winreg::enums::*;
        use winreg::RegKey;
        use winreg::RegValue;

        let bytes = value.bytes()?;
        let vtype = match value.value_type {
            0 => REG_NONE,
            1 => REG_SZ,
            2 => REG_EXPAND_SZ,
            3 => REG_BINARY,
            4 => REG_DWORD,
            5 => REG_DWORD_BIG_ENDIAN,
            6 => REG_LINK,
            7 => REG_MULTI_SZ,
            8 => REG_RESOURCE_LIST,
            9 => REG_FULL_RESOURCE_DESCRIPTOR,
            10 => REG_RESOURCE_REQUIREMENTS_LIST,
            11 => REG_QWORD,
            other => {
                return Err(BackupError::InvalidBackup(format!(
                    "不支持的注册表值类型 {}",
                    other
                )))
            }
        };
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let key = hklm
            .open_subkey_with_flags(
                crate::model::MACHINE_GUID_KEY,
                KEY_WRITE | KEY_READ | KEY_WOW64_64KEY,
            )
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::PermissionDenied {
                    BackupError::InsufficientPermissions
                } else {
                    BackupError::RegistryWriteError(error.to_string())
                }
            })?;
        key.set_raw_value(crate::model::MACHINE_GUID_VALUE, &RegValue { bytes, vtype })
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::PermissionDenied {
                    BackupError::InsufficientPermissions
                } else {
                    BackupError::RegistryWriteError(error.to_string())
                }
            })
    }
}

#[cfg(not(windows))]
struct UnsupportedRegistry;

#[cfg(not(windows))]
impl RegistryBackend for UnsupportedRegistry {
    fn read_raw(&self) -> Result<RawRegistryValue, BackupError> {
        Err(BackupError::UnsupportedPlatform)
    }

    fn check_write_access(&self) -> Result<(), BackupError> {
        Err(BackupError::UnsupportedPlatform)
    }

    fn write_raw(&self, _value: &RawRegistryValue) -> Result<(), BackupError> {
        Err(BackupError::UnsupportedPlatform)
    }
}

#[cfg(test)]
pub mod fake {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::RegistryBackend;
    use crate::model::{generate_random_guid, BackupError, RawRegistryValue, REG_SZ_TYPE};

    #[derive(Debug, Clone, Copy)]
    pub enum FakeWrite {
        Apply,
        Error,
        Corrupt,
    }

    struct State {
        value: Option<RawRegistryValue>,
        writable: bool,
        script: VecDeque<FakeWrite>,
        reads: usize,
        change_after_reads: Option<(usize, String)>,
    }

    /// In-memory registry used by all default unit tests. It can never touch HKLM.
    pub struct FakeRegistry {
        state: Mutex<State>,
    }

    impl FakeRegistry {
        pub fn new(initial_guid: Option<&str>) -> Self {
            Self {
                state: Mutex::new(State {
                    value: initial_guid.map(RawRegistryValue::from_guid),
                    writable: true,
                    script: VecDeque::new(),
                    reads: 0,
                    change_after_reads: None,
                }),
            }
        }

        pub fn set_writable(&self, writable: bool) {
            self.state.lock().unwrap().writable = writable;
        }

        pub fn set_raw(&self, value: RawRegistryValue) {
            self.state.lock().unwrap().value = Some(value);
        }

        pub fn script(&self, actions: impl IntoIterator<Item = FakeWrite>) {
            self.state.lock().unwrap().script = actions.into_iter().collect();
        }

        /// Simulates another process changing the registry after `after` reads.
        pub fn change_after_reads(&self, after: usize, guid: &str) {
            self.state.lock().unwrap().change_after_reads = Some((after, guid.to_string()));
        }

        pub fn current(&self) -> Option<RawRegistryValue> {
            self.state.lock().unwrap().value.clone()
        }
    }

    impl RegistryBackend for FakeRegistry {
        fn read_raw(&self) -> Result<RawRegistryValue, BackupError> {
            let mut state = self.state.lock().unwrap();
            state.reads += 1;
            if let Some((after, guid)) = state.change_after_reads.clone() {
                if state.reads >= after {
                    state.value = Some(RawRegistryValue::from_guid(&guid));
                    state.change_after_reads = None;
                }
            }
            state.value.clone().ok_or(BackupError::NotFound)
        }

        fn check_write_access(&self) -> Result<(), BackupError> {
            if self.state.lock().unwrap().writable {
                Ok(())
            } else {
                Err(BackupError::InsufficientPermissions)
            }
        }

        fn write_raw(&self, value: &RawRegistryValue) -> Result<(), BackupError> {
            let mut state = self.state.lock().unwrap();
            if !state.writable {
                return Err(BackupError::InsufficientPermissions);
            }
            match state.script.pop_front().unwrap_or(FakeWrite::Apply) {
                FakeWrite::Apply => {
                    state.value = Some(value.clone());
                    Ok(())
                }
                FakeWrite::Error => {
                    Err(BackupError::RegistryWriteError("模拟注册表写入失败".into()))
                }
                FakeWrite::Corrupt => {
                    // A different, valid GUID so readback can detect a wrong value.
                    let wrong = generate_random_guid()?;
                    state.value = Some(RawRegistryValue {
                        value_type: REG_SZ_TYPE,
                        raw_data_hex: crate::model::to_hex(&crate::model::encode_reg_sz(&wrong)),
                    });
                    Ok(())
                }
            }
        }
    }
}

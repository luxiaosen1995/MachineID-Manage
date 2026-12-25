use std::fs;
use std::path::Path;

use hmac::{Hmac, Mac};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::Sha256;

use crate::model::{from_hex, to_hex, BackupError, BackupRecord};
use crate::storage::atomic_write;

type HmacSha256 = Hmac<Sha256>;

/// Local signing key for backup integrity. On Windows the 32-byte key is
/// protected with DPAPI (CRYPTPROTECT_LOCAL_MACHINE, machine-scoped so elevated
/// helpers under another admin account can decrypt it); only the protected blob is persisted.
#[derive(Clone)]
pub struct IntegrityKey {
    bytes: [u8; 32],
}

impl IntegrityKey {
    fn generate() -> Self {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        Self { bytes }
    }

    #[cfg(test)]
    pub fn test_key() -> Self {
        Self { bytes: [0x5a; 32] }
    }

    pub fn sign_record(&self, mut record: BackupRecord) -> Result<BackupRecord, BackupError> {
        record.sha256 = record.compute_sha256()?;
        record.hmac_sha256 = self.sign_raw(&record.hmac_payload()?);
        Ok(record)
    }

    pub fn verify_record(&self, record: &BackupRecord) -> Result<(), BackupError> {
        record.verify()?;
        if record.hmac_sha256.is_empty() {
            return Err(BackupError::InvalidBackup(
                "缺少本地 HMAC-SHA256 签名，备份未受信任".into(),
            ));
        }
        if self.verify_raw(&record.hmac_payload()?, &record.hmac_sha256) {
            Ok(())
        } else {
            Err(BackupError::InvalidBackup(
                "HMAC-SHA256 校验失败，备份可能被篡改或来自其他安装".into(),
            ))
        }
    }

    pub fn sign_raw(&self, bytes: &[u8]) -> String {
        let mut mac =
            HmacSha256::new_from_slice(&self.bytes).expect("HMAC accepts keys of any size");
        mac.update(bytes);
        to_hex(&mac.finalize().into_bytes())
    }

    pub fn verify_raw(&self, bytes: &[u8], expected_hex: &str) -> bool {
        let Some(expected) = from_hex(expected_hex) else {
            return false;
        };
        let mut mac =
            HmacSha256::new_from_slice(&self.bytes).expect("HMAC accepts keys of any size");
        mac.update(bytes);
        mac.verify_slice(&expected).is_ok()
    }

    /// Load or create the local key file. A corrupt key file is an error and is
    /// never silently replaced because replacing it would invalidate every
    /// previously signed backup.
    pub fn load_or_create(path: &Path) -> Result<(Self, bool), BackupError> {
        if path.exists() {
            let content = fs::read_to_string(path).map_err(|error| {
                BackupError::StorageError(format!("读取完整性密钥失败: {error}"))
            })?;
            let content = content.trim();
            let encoded = content
                .strip_prefix("dpapi:")
                .or_else(|| content.strip_prefix("plain:"))
                .ok_or_else(|| BackupError::InvalidBackup("完整性密钥文件格式无效".into()))?;
            let blob = from_hex(encoded)
                .ok_or_else(|| BackupError::InvalidBackup("完整性密钥不是有效十六进制".into()))?;
            let plain = if content.starts_with("dpapi:") {
                unprotect_with_dpapi(&blob)?
            } else {
                #[cfg(windows)]
                {
                    return Err(BackupError::InvalidBackup(
                        "Windows 上不接受未受 DPAPI 保护的完整性密钥".into(),
                    ));
                }
                #[cfg(not(windows))]
                {
                    blob
                }
            };
            let bytes: [u8; 32] = plain
                .as_slice()
                .try_into()
                .map_err(|_| BackupError::InvalidBackup("完整性密钥长度不是 32 字节".into()))?;
            return Ok((Self { bytes }, false));
        }

        let key = Self::generate();
        let protected = protect_with_dpapi(&key.bytes)?;
        let prefix = if cfg!(windows) { "dpapi:" } else { "plain:" };
        let content = format!("{prefix}{}\n", to_hex(&protected));
        atomic_write(path, content.as_bytes())?;
        Ok((key, true))
    }

    pub fn load_existing(path: &Path) -> Result<Self, BackupError> {
        if !path.exists() {
            return Err(BackupError::InvalidBackup(
                "完整性密钥不存在，拒绝未受信任的请求".into(),
            ));
        }
        let (key, _) = Self::load_or_create(path)?;
        Ok(key)
    }
}

#[cfg(windows)]
fn protect_with_dpapi(plain: &[u8]) -> Result<Vec<u8>, BackupError> {
    dpapi_call(plain, true)
}

#[cfg(windows)]
fn unprotect_with_dpapi(blob: &[u8]) -> Result<Vec<u8>, BackupError> {
    dpapi_call(blob, false)
}

#[cfg(windows)]
fn dpapi_call(input: &[u8], protect: bool) -> Result<Vec<u8>, BackupError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_LOCAL_MACHINE,
        CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input_blob = CRYPT_INTEGER_BLOB {
        cbData: input
            .len()
            .try_into()
            .map_err(|_| BackupError::StorageError("DPAPI 输入过大".into()))?,
        pbData: input.as_ptr() as *mut u8,
    };
    let mut output_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(
                &input_blob,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_LOCAL_MACHINE | CRYPTPROTECT_UI_FORBIDDEN,
                &mut output_blob,
            )
        } else {
            CryptUnprotectData(
                &input_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output_blob,
            )
        }
    }
    .map_err(|_| BackupError::StorageError("Windows DPAPI 保护/解保护失败".into()))?;

    let output = if output_blob.pbData.is_null() {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(output_blob.pbData, output_blob.cbData as usize) }
            .to_vec()
    };
    if !output_blob.pbData.is_null() {
        let _ = unsafe { LocalFree(HLOCAL(output_blob.pbData as _)) };
    }
    Ok(output)
}

#[cfg(not(windows))]
fn protect_with_dpapi(plain: &[u8]) -> Result<Vec<u8>, BackupError> {
    Ok(plain.to_vec())
}

#[cfg(not(windows))]
fn unprotect_with_dpapi(blob: &[u8]) -> Result<Vec<u8>, BackupError> {
    Ok(blob.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BackupReason, RawRegistryValue};
    use tempfile::TempDir;

    const A: &str = "550e8400-e29b-41d4-a716-446655440000";

    fn record() -> BackupRecord {
        BackupRecord::new(
            "rec".into(),
            "op".into(),
            &RawRegistryValue::from_guid(A),
            BackupReason::Manual,
        )
        .unwrap()
    }

    #[test]
    fn hmac_detects_tampering_and_missing_signature() {
        let key = IntegrityKey::test_key();
        let mut signed = key.sign_record(record()).unwrap();
        key.verify_record(&signed).unwrap();
        signed.raw_data_hex.push_str("00");
        assert!(matches!(
            key.verify_record(&signed),
            Err(BackupError::InvalidBackup(message)) if message.contains("SHA-256")
        ));
        let mut unsigned = record();
        unsigned.sha256 = unsigned.compute_sha256().unwrap();
        assert!(matches!(
            key.verify_record(&unsigned),
            Err(BackupError::InvalidBackup(message)) if message.contains("签名")
        ));
    }

    #[test]
    fn tampered_checksum_with_attacker_rehash_still_fails_hmac() {
        let key = IntegrityKey::test_key();
        let mut signed = key.sign_record(record()).unwrap();
        signed.app_version = "attacker-rehashed".into();
        // The plain SHA covers the changed field, but only the original HMAC is accepted.
        signed.sha256 = signed.compute_sha256().unwrap();
        assert!(matches!(
            key.verify_record(&signed),
            Err(BackupError::InvalidBackup(message)) if message.contains("HMAC")
        ));
    }

    #[test]
    fn dpapi_key_round_trips_and_rejects_corruption() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("integrity.key");
        let (key, created) = IntegrityKey::load_or_create(&path).unwrap();
        assert!(created);
        let signed = key.sign_record(record()).unwrap();
        key.verify_record(&signed).unwrap();

        let (loaded, created_again) = IntegrityKey::load_or_create(&path).unwrap();
        assert!(!created_again);
        loaded.verify_record(&signed).unwrap();
        assert_eq!(key.sign_raw(b"same"), loaded.sign_raw(b"same"));

        fs::write(&path, "corrupt").unwrap();
        assert!(IntegrityKey::load_or_create(&path).is_err());
    }
}

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use std::fs;
use std::path::Path;

const CIPHERTEXT_PREFIX: &str = "v1:";
const BACKUP_MAGIC: &[u8; 6] = b"MDBK1\0";
const PBKDF2_ITERATIONS: u32 = 210_000;

/// RFC 8018 标准 PBKDF2-HMAC-SHA256 派生 256-bit 备份主密钥（零额外依赖）
pub fn derive_pbkdf2_sha256_key(passphrase: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    type HmacSha256 = Hmac<Sha256>;
    // SHA-256 输出恰好 32 字节（单块 block_index = 1）
    let mut mac = <HmacSha256 as Mac>::new_from_slice(passphrase).expect("HMAC key");
    mac.update(salt);
    mac.update(&1u32.to_be_bytes());
    let mut u = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&u);

    for _ in 1..iterations.max(1) {
        let mut round = <HmacSha256 as Mac>::new_from_slice(passphrase).expect("HMAC key");
        round.update(&u);
        u = round.finalize().into_bytes();
        for (o, b) in out.iter_mut().zip(u.iter()) {
            *o ^= *b;
        }
    }
    out
}

/// 使用用户迁移主密码加密全量备份包（格式：MDBK1\0 + 16B Salt + 12B Nonce + AES-256-GCM 密文）
pub fn encrypt_portable_backup(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.chars().count() < 6 || passphrase.trim().is_empty() {
        return Err("加密备份主密码长度至少需要 6 个字符且不能全为空白".to_string());
    }
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let key = derive_pbkdf2_sha256_key(passphrase.as_bytes(), &salt, PBKDF2_ITERATIONS);
    let cipher =
        Aes256Gcm::new_from_slice(&key).map_err(|_| "初始化备份加密器失败".to_string())?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext)
        .map_err(|_| "加密全量备份数据失败".to_string())?;

    let mut out = Vec::with_capacity(6 + 16 + 12 + ciphertext.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// 解密并校验 `.mdbak` 全量加密迁移包
pub fn decrypt_portable_backup(blob: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    if blob.len() < 6 + 16 + 12 + 16 || &blob[..6] != BACKUP_MAGIC {
        return Err("不是有效的 MailDesk 加密备份文件 (.mdbak)".to_string());
    }
    let salt = &blob[6..22];
    let nonce_bytes = &blob[22..34];
    let ciphertext = &blob[34..];

    let key = derive_pbkdf2_sha256_key(passphrase.as_bytes(), salt, PBKDF2_ITERATIONS);
    let cipher =
        Aes256Gcm::new_from_slice(&key).map_err(|_| "初始化备份解密器失败".to_string())?;
    cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| "备份主密码不正确或备份文件已被篡改损坏".to_string())
}

#[derive(Clone)]
pub struct CredentialCipher {
    raw_key: [u8; 32],
}

impl CredentialCipher {
    pub fn from_raw_key(raw_key: [u8; 32]) -> Self {
        Self { raw_key }
    }

    pub fn load_or_create(key_path: &Path) -> Result<Self, String> {
        if let Some(parent) = key_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("无法创建主密钥目录 {}: {e}", parent.display()))?;
        }
        if key_path.exists() {
            let protected = fs::read(key_path)
                .map_err(|e| format!("无法读取主密钥文件 {}: {e}", key_path.display()))?;
            if protected.is_empty() {
                return Err("本地主密钥文件为空".to_string());
            }
            let raw = unprotect_master_key(key_path, &protected)?;
            if raw.len() != 32 {
                return Err("本地主密钥长度异常".to_string());
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&raw);
            Ok(Self::from_raw_key(key))
        } else {
            let mut raw_key = [0u8; 32];
            rand::thread_rng().fill_bytes(&mut raw_key);
            let protected = protect_master_key(key_path, &raw_key)?;
            let tmp_path = key_path.with_extension("key.tmp");
            fs::write(&tmp_path, &protected)
                .map_err(|e| format!("无法写入主密钥临时文件: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
            }
            fs::rename(&tmp_path, key_path)
                .map_err(|e| format!("无法原子替换主密钥文件: {e}"))?;
            Ok(Self::from_raw_key(raw_key))
        }
    }

    pub fn encrypt_text(&self, plaintext: &str) -> Result<String, String> {
        if plaintext.is_empty() {
            return Ok(String::new());
        }
        let cipher = Aes256Gcm::new_from_slice(&self.raw_key)
            .map_err(|_| "初始化 AES-256-GCM 失败".to_string())?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let encrypted = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|_| "加密凭据失败".to_string())?;
        let mut combined = Vec::with_capacity(12 + encrypted.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&encrypted);
        Ok(format!("{CIPHERTEXT_PREFIX}{}", URL_SAFE_NO_PAD.encode(combined)))
    }

    pub fn decrypt_text(&self, token: &str) -> Result<String, String> {
        if token.is_empty() {
            return Ok(String::new());
        }
        let encoded = token
            .strip_prefix(CIPHERTEXT_PREFIX)
            .ok_or_else(|| "凭据密文版本标识无效".to_string())?;
        let combined = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| "凭据密文 Base64 解码失败".to_string())?;
        if combined.len() < 12 + 16 {
            return Err("凭据密文已损坏".to_string());
        }
        let (nonce_bytes, ciphertext) = combined.split_at(12);
        let cipher = Aes256Gcm::new_from_slice(&self.raw_key)
            .map_err(|_| "初始化 AES-256-GCM 失败".to_string())?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
            .map_err(|_| "凭据密文解密校验失败或不属于当前系统用户".to_string())?;
        String::from_utf8(plaintext).map_err(|_| "凭据明文 UTF-8 解码失败".to_string())
    }
}

impl Drop for CredentialCipher {
    fn drop(&mut self) {
        self.raw_key.fill(0);
    }
}

#[cfg(windows)]
fn protect_master_key(_key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};

    let desc: Vec<u16> = "MailDesk master key\0".encode_utf16().collect();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            desc.as_ptr(),
            null(),
            null_mut(),
            null(),
            0,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("Windows DPAPI 保护主密钥失败".to_string());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let result = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as _);
    }
    Ok(result)
}

#[cfg(windows)]
fn unprotect_master_key(_key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            null_mut(),
            null(),
            null_mut(),
            null(),
            0,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("无法通过 Windows DPAPI 解密主密钥，请使用创建该数据库的系统用户运行".to_string());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let result = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as _);
    }
    Ok(result)
}

#[cfg(target_os = "macos")]
const MACOS_KEYCHAIN_SERVICE: &str = "com.maildesk.credentials.master-key";
#[cfg(target_os = "macos")]
const MACOS_KEYCHAIN_MARKER_PREFIX: &[u8] = b"maildesk-keychain-v1:";

#[cfg(target_os = "macos")]
fn macos_keychain_account_for_path(key_path: &Path) -> String {
    use sha2::Digest;
    let resolved = fs::canonicalize(key_path).unwrap_or_else(|_| {
        if let Some(parent) = key_path.parent() {
            if let Ok(canon_parent) = fs::canonicalize(parent) {
                if let Some(name) = key_path.file_name() {
                    return canon_parent.join(name);
                }
            }
        }
        key_path.to_path_buf()
    });
    let mut hasher = Sha256::new();
    hasher.update(resolved.to_string_lossy().as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(target_os = "macos")]
fn protect_master_key(key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    if std::env::var("MAILDESK_STARTUP_PROBE").ok().as_deref() == Some("1") {
        return Ok(data.to_vec());
    }
    let account = macos_keychain_account_for_path(key_path);
    let encoded = URL_SAFE_NO_PAD.encode(data);
    let output = std::process::Command::new("/usr/bin/security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            MACOS_KEYCHAIN_SERVICE,
            "-a",
            &account,
            "-l",
            "MailDesk Master Key",
            "-w",
            &encoded,
        ])
        .output()
        .map_err(|e| format!("调用 macOS 钥匙串服务失败: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("无法将主密钥保存到 macOS 钥匙串: {}", stderr.trim()));
    }
    let mut marker = Vec::from(MACOS_KEYCHAIN_MARKER_PREFIX);
    marker.extend_from_slice(account.as_bytes());
    Ok(marker)
}

#[cfg(target_os = "macos")]
fn unprotect_master_key(key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    if std::env::var("MAILDESK_STARTUP_PROBE").ok().as_deref() == Some("1") && data.len() == 32 {
        return Ok(data.to_vec());
    }
    if let Some(rest) = data.strip_prefix(MACOS_KEYCHAIN_MARKER_PREFIX) {
        let account = std::str::from_utf8(rest)
            .map(|s| s.trim().to_string())
            .map_err(|_| "macOS 钥匙串标记格式无效".to_string())?;
        if account.is_empty() {
            return Err("macOS 钥匙串账户标识为空".to_string());
        }
        let output = std::process::Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                MACOS_KEYCHAIN_SERVICE,
                "-a",
                &account,
                "-w",
            ])
            .output()
            .map_err(|e| format!("查询 macOS 钥匙串失败: {e}"))?;
        if !output.status.success() {
            return Err("无法从 macOS 钥匙串读取 MailDesk 主密钥，请确认钥匙串访问权限".to_string());
        }
        let secret_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if secret_str.is_empty() {
            return Err("macOS 钥匙串中的 MailDesk 主密钥为空".to_string());
        }
        return URL_SAFE_NO_PAD
            .decode(secret_str.trim_end_matches('='))
            .map_err(|_| "macOS 钥匙串主密钥 Base64 解码失败".to_string());
    }
    // 兼容开发环境下 32 字节原始密钥并自动迁移升级至钥匙串
    if data.len() == 32 {
        if let Ok(marker) = protect_master_key(key_path, data) {
            let _ = fs::write(key_path, marker);
        }
        return Ok(data.to_vec());
    }
    Err("无效的 macOS 主密钥标记文件".to_string())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn protect_master_key(_key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn unprotect_master_key(_key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

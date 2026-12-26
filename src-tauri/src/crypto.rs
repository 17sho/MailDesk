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

#[cfg(any(target_os = "macos", target_os = "linux"))]
const SYSTEM_KEYRING_SERVICE: &str = "com.maildesk.credentials.master-key";
#[cfg(target_os = "macos")]
const MACOS_KEYCHAIN_MARKER_PREFIX: &[u8] = b"maildesk-keychain-v1:";
#[cfg(target_os = "linux")]
const LINUX_LIBSECRET_MARKER_PREFIX: &[u8] = b"maildesk-libsecret-v1:";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const LINUX_LOCAL_VAULT_MARKER_PREFIX: &[u8] = b"maildesk-linux-local-v1:";

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn canonical_key_path_string(key_path: &Path) -> String {
    if let (Some(parent), Some(name)) = (key_path.parent(), key_path.file_name()) {
        if let Ok(canon_parent) = fs::canonicalize(parent) {
            return canon_parent.join(name).to_string_lossy().into_owned();
        }
    }
    fs::canonicalize(key_path)
        .unwrap_or_else(|_| key_path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn vault_account_for_path(key_path: &Path) -> String {
    use sha2::Digest;
    let resolved = canonical_key_path_string(key_path);
    let mut hasher = Sha256::new();
    hasher.update(resolved.as_bytes());
    hex::encode(hasher.finalize())
}

/// 使用本机机器特征材料派生 PBKDF2-HMAC-SHA256 密钥，通过 AES-256-GCM 封装 32 字节主密钥（Linux 无钥匙串桌面/平铺窗口管理器高强度回退）
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn encrypt_linux_local_vault_blob(
    raw_key: &[u8],
    binding_material: &[u8],
) -> Result<Vec<u8>, String> {
    use aes_gcm::aead::Payload;
    if binding_material.is_empty() {
        return Err("Linux 本机密钥绑定特征为空".to_string());
    }
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let wrap_key = derive_pbkdf2_sha256_key(binding_material, &salt, PBKDF2_ITERATIONS);
    let cipher =
        Aes256Gcm::new_from_slice(&wrap_key).map_err(|_| "初始化 Linux 本机密钥封装器失败".to_string())?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: raw_key,
                aad: b"maildesk-linux-local-v1",
            },
        )
        .map_err(|_| "加密 Linux 本机主密钥失败".to_string())?;

    let mut payload = Vec::with_capacity(16 + 12 + ciphertext.len());
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&ciphertext);

    let encoded = URL_SAFE_NO_PAD.encode(&payload);
    let mut out = Vec::with_capacity(LINUX_LOCAL_VAULT_MARKER_PREFIX.len() + encoded.len());
    out.extend_from_slice(LINUX_LOCAL_VAULT_MARKER_PREFIX);
    out.extend_from_slice(encoded.as_bytes());
    Ok(out)
}

/// 解密并校验 `maildesk-linux-local-v1:<url_safe_b64>` 本机绑定主密钥密文
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn decrypt_linux_local_vault_blob(
    marker_data: &[u8],
    binding_material: &[u8],
) -> Result<Vec<u8>, String> {
    use aes_gcm::aead::Payload;
    let rest = marker_data
        .strip_prefix(LINUX_LOCAL_VAULT_MARKER_PREFIX)
        .ok_or_else(|| "无效的 Linux 本机主密钥标记前缀".to_string())?;
    let b64_str = std::str::from_utf8(rest)
        .map(str::trim)
        .map_err(|_| "Linux 本机主密钥标记编码无效".to_string())?;
    let payload = URL_SAFE_NO_PAD
        .decode(b64_str.trim_end_matches('='))
        .map_err(|_| "Linux 本机主密钥 Base64 解码失败".to_string())?;
    if payload.len() < 16 + 12 + 16 {
        return Err("Linux 本机主密钥密文长度已损坏".to_string());
    }
    let salt = &payload[..16];
    let nonce_bytes = &payload[16..28];
    let ciphertext = &payload[28..];

    let wrap_key = derive_pbkdf2_sha256_key(binding_material, salt, PBKDF2_ITERATIONS);
    let cipher =
        Aes256Gcm::new_from_slice(&wrap_key).map_err(|_| "初始化 Linux 本机密钥解封器失败".to_string())?;
    cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: b"maildesk-linux-local-v1",
            },
        )
        .map_err(|_| "无法解密 Linux 本机主密钥（机器特征不匹配或密钥文件已损坏）".to_string())
}

#[cfg(target_os = "macos")]
fn protect_master_key(key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    if std::env::var("MAILDESK_STARTUP_PROBE").ok().as_deref() == Some("1") {
        return Ok(data.to_vec());
    }
    let account = vault_account_for_path(key_path);
    let encoded = URL_SAFE_NO_PAD.encode(data);
    let output = std::process::Command::new("/usr/bin/security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            SYSTEM_KEYRING_SERVICE,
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
                SYSTEM_KEYRING_SERVICE,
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

#[cfg(target_os = "linux")]
fn collect_linux_machine_binding_material(key_path: &Path) -> Vec<u8> {
    let machine_id = fs::read_to_string("/etc/machine-id")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            fs::read_to_string("/var/lib/dbus/machine-id")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "maildesk-linux-fallback-machine".to_string());
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USER"))
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_default();
    let canon_path = canonical_key_path_string(key_path);
    format!("maildesk-linux-vault-v1|{machine_id}|{home}|{canon_path}").into_bytes()
}

#[cfg(target_os = "linux")]
fn run_secret_tool_with_timeout(
    args: &[&str],
    stdin_payload: Option<&[u8]>,
    timeout_ms: u64,
) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut cmd = Command::new("secret-tool");
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_payload.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 secret-tool 失败: {e}"))?;
    if let Some(input) = stdin_payload {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(input)
                .map_err(|e| format!("写入 secret-tool 标准输入失败: {e}"))?;
        }
    }

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout_str = String::new();
                let mut stderr_str = String::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_string(&mut stdout_str);
                }
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_string(&mut stderr_str);
                }
                if status.success() {
                    return Ok(stdout_str);
                }
                return Err(format!(
                    "secret-tool 返回非零退出码: {}",
                    stderr_str.trim()
                ));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("调用 secret-tool 超时（桌面钥匙串可能未解锁）".to_string());
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待 secret-tool 状态异常: {e}"));
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn protect_master_key(key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    if std::env::var("MAILDESK_STARTUP_PROBE").ok().as_deref() == Some("1") {
        return Ok(data.to_vec());
    }

    // 优先尝试系统 Secret Service (GNOME Keyring / KDE Wallet)
    let has_dbus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if has_dbus {
        let account = vault_account_for_path(key_path);
        let encoded = URL_SAFE_NO_PAD.encode(data);
        if run_secret_tool_with_timeout(
            &[
                "store",
                "--label=MailDesk Master Key",
                "service",
                SYSTEM_KEYRING_SERVICE,
                "account",
                &account,
            ],
            Some(encoded.as_bytes()),
            2500,
        )
        .is_ok()
        {
            let mut marker = Vec::from(LINUX_LIBSECRET_MARKER_PREFIX);
            marker.extend_from_slice(account.as_bytes());
            return Ok(marker);
        }
    }

    // 无钥匙串桌面环境（i3 / Sway / Hyprland / VNC）回退至本机机器特征 PBKDF2 + AES-256-GCM 封装
    let material = collect_linux_machine_binding_material(key_path);
    encrypt_linux_local_vault_blob(data, &material)
}

#[cfg(target_os = "linux")]
fn unprotect_master_key(key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    if std::env::var("MAILDESK_STARTUP_PROBE").ok().as_deref() == Some("1") && data.len() == 32 {
        return Ok(data.to_vec());
    }

    if let Some(rest) = data.strip_prefix(LINUX_LIBSECRET_MARKER_PREFIX) {
        let account = std::str::from_utf8(rest)
            .map(|s| s.trim().to_string())
            .map_err(|_| "Linux Secret Service 标记格式无效".to_string())?;
        if account.is_empty() {
            return Err("Linux Secret Service 账户标识为空".to_string());
        }
        let stdout = run_secret_tool_with_timeout(
            &[
                "lookup",
                "service",
                SYSTEM_KEYRING_SERVICE,
                "account",
                &account,
            ],
            None,
            3000,
        )
        .map_err(|e| format!("无法从 Linux 系统密钥环读取 MailDesk 主密钥 ({e})"))?;
        let secret_str = stdout.trim();
        if secret_str.is_empty() {
            return Err("Linux 系统密钥环中的 MailDesk 主密钥为空".to_string());
        }
        return URL_SAFE_NO_PAD
            .decode(secret_str.trim_end_matches('='))
            .or_else(|_| base64::engine::general_purpose::STANDARD.decode(secret_str))
            .map_err(|_| "Linux 系统密钥环主密钥 Base64 解码失败".to_string());
    }

    if data.starts_with(LINUX_LOCAL_VAULT_MARKER_PREFIX) {
        let material = collect_linux_machine_binding_material(key_path);
        return decrypt_linux_local_vault_blob(data, &material);
    }

    // 向下兼容已有裸 32 字节开发密钥文件，并自动原地原子迁移为 0600 加密密钥文件
    if data.len() == 32 {
        if let Ok(protected) = protect_master_key(key_path, data) {
            let tmp_path = key_path.with_extension("key.mig.tmp");
            if fs::write(&tmp_path, &protected).is_ok() {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
                let _ = fs::rename(&tmp_path, key_path);
            }
        }
        return Ok(data.to_vec());
    }

    Err("无效的 Linux 主密钥文件格式".to_string())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn protect_master_key(_key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn unprotect_master_key(_key_path: &Path, data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

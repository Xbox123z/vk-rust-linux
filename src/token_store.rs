//! 令牌存储：优先系统 keyring（secret-service，经 `secret-tool` 命令行），
//! 不可用/失败时自动回退到 0600 权限文件。令牌不进 argv（走 stdin）、不进日志。

use crate::config::StoredToken;
use crate::error::{VkError, VkResult};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const KEYRING_SERVICE: &str = "vk-rust-linux";
pub const KEYRING_ACCOUNT: &str = "access-token";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageBackend {
    Keyring,
    FileFallback,
}

impl StorageBackend {
    pub fn describe_zh(&self) -> &'static str {
        match self {
            StorageBackend::Keyring => "系统 keyring（secret-service）",
            StorageBackend::FileFallback => "本机文件（0600 权限，keyring 不可用时自动回退）",
        }
    }
}

/// 纯函数：根据 secret-tool 是否存在、是否被环境变量禁用，决定尝试顺序（便于单测）。
pub fn choose_backend(secret_tool_available: bool, keyring_disabled: bool) -> StorageBackend {
    if secret_tool_available && !keyring_disabled {
        StorageBackend::Keyring
    } else {
        StorageBackend::FileFallback
    }
}

pub fn secret_tool_available() -> bool {
    Command::new("secret-tool")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success() || s.code().is_some())
        .unwrap_or(false)
}

pub fn keyring_disabled_by_env() -> bool {
    std::env::var("VK_DISABLE_KEYRING").map(|v| v == "1").unwrap_or(false)
}

/// 界面展示用：当前环境下令牌会存到哪里（不实际读取令牌，避免触发解锁弹窗）。
pub fn storage_description_zh() -> String {
    match choose_backend(secret_tool_available(), keyring_disabled_by_env()) {
        StorageBackend::Keyring => {
            "令牌存储：系统 keyring（secret-service）优先，失败自动回退 0600 文件".into()
        }
        StorageBackend::FileFallback => {
            "令牌存储：本机 0600 文件（未检测到 secret-tool/keyring，已自动回退）".into()
        }
    }
}

fn keyring_store(json: &str) -> VkResult<()> {
    let mut child = Command::new("secret-tool")
        .args(["store", "--label=VK Rust Linux access token", "service", KEYRING_SERVICE, "account", KEYRING_ACCOUNT])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| VkError::Io(format!("secret-tool 启动失败：{e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(json.as_bytes())
            .map_err(|e| VkError::Io(format!("写入 keyring 失败：{e}")))?;
    }
    let status = child.wait().map_err(|e| VkError::Io(e.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(VkError::Io("secret-tool store 失败".into()))
    }
}

fn keyring_lookup() -> Option<String> {
    let out = Command::new("secret-tool")
        .args(["lookup", "service", KEYRING_SERVICE, "account", KEYRING_ACCOUNT])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn keyring_clear() {
    let _ = Command::new("secret-tool")
        .args(["clear", "service", KEYRING_SERVICE, "account", KEYRING_ACCOUNT])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn token_file_in(dir: &Path) -> PathBuf {
    dir.join("token.json")
}

/// 保存令牌。allow_keyring=false 时只写文件（测试隔离用，避免污染真实 keyring）。
/// 返回实际使用的后端。
pub fn save_token(dir: &Path, token: &StoredToken, allow_keyring: bool) -> VkResult<StorageBackend> {
    let json = serde_json::to_string_pretty(token).unwrap();
    let backend = choose_backend(allow_keyring && secret_tool_available(), keyring_disabled_by_env());
    if backend == StorageBackend::Keyring {
        match keyring_store(&json) {
            Ok(()) => {
                // keyring 成功后删掉旧文件，避免两处都留令牌
                let _ = std::fs::remove_file(token_file_in(dir));
                return Ok(StorageBackend::Keyring);
            }
            Err(_) => {
                // 自动回退文件，不报错打断登录
            }
        }
    }
    crate::config::write_private(&token_file_in(dir), &json)?;
    Ok(StorageBackend::FileFallback)
}

pub fn load_token(dir: &Path, allow_keyring: bool) -> Option<StoredToken> {
    if allow_keyring && !keyring_disabled_by_env() {
        if let Some(json) = keyring_lookup() {
            if let Ok(t) = serde_json::from_str::<StoredToken>(&json) {
                if !t.access_token.trim().is_empty() {
                    return Some(t);
                }
            }
        }
    }
    let s = std::fs::read_to_string(token_file_in(dir)).ok()?;
    let t: StoredToken = serde_json::from_str(&s).ok()?;
    if t.access_token.trim().is_empty() { None } else { Some(t) }
}

pub fn clear_token(dir: &Path, allow_keyring: bool) {
    if allow_keyring {
        keyring_clear();
    }
    let _ = std::fs::remove_file(token_file_in(dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_choice() {
        assert_eq!(choose_backend(true, false), StorageBackend::Keyring);
        assert_eq!(choose_backend(false, false), StorageBackend::FileFallback);
        assert_eq!(choose_backend(true, true), StorageBackend::FileFallback);
    }

    #[test]
    fn file_fallback_roundtrip_0600() {
        let dir = std::env::temp_dir().join(format!("vk-token-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tok = StoredToken { access_token: "mock-token-123".into(), user_id: Some(7), expires_at_unix: None };
        let backend = save_token(&dir, &tok, false).unwrap();
        assert_eq!(backend, StorageBackend::FileFallback);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(token_file_in(&dir)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let loaded = load_token(&dir, false).unwrap();
        assert_eq!(loaded.user_id, Some(7));
        clear_token(&dir, false);
        assert!(load_token(&dir, false).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

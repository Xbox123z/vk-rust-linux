use crate::error::{VkError, VkResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_REDIRECT_URI: &str = "http://127.0.0.1:8765/callback";
pub const DEFAULT_SCOPES: &str = "wall,friends,groups,photos,offline,status,messages,video,audio";
pub const DEFAULT_API_BASE_URL: &str = "https://api.vk.ru";

/// API base 只允许官方地址或本机 mock（127.0.0.1/localhost），防止令牌被发到第三方服务器。
pub fn validate_api_base_url(url: &str) -> VkResult<String> {
    let u = url.trim().trim_end_matches('/');
    if u == DEFAULT_API_BASE_URL {
        return Ok(u.to_string());
    }
    let parsed = url::Url::parse(u).map_err(|_| VkError::Config(format!("API 地址无效：{u}")))?;
    let host = parsed.host_str().unwrap_or("");
    if parsed.scheme() == "http" && (host == "127.0.0.1" || host == "localhost") {
        return Ok(u.to_string());
    }
    Err(VkError::Config(
        "API 地址只允许官方 https://api.vk.ru 或本机 mock（http://127.0.0.1:端口），已拒绝其它地址以保护令牌".into(),
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// 在 dev.vk.com 自建应用得到的 client_id（数字字符串）。留空则只能粘贴令牌。
    pub client_id: String,
    /// 可选：应用的 client_secret（仅存本机 0600 文件，切勿分享）。为空时走粘贴令牌兜底。
    #[serde(default)]
    pub client_secret: String,
    pub redirect_uri: String,
    pub scopes: String,
    /// 默认官方 https://api.vk.ru；本地自测可填 http://127.0.0.1:端口（mock）。
    #[serde(default = "default_api_base_url")]
    pub api_base_url: String,
}

fn default_api_base_url() -> String {
    DEFAULT_API_BASE_URL.to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            client_secret: String::new(),
            redirect_uri: DEFAULT_REDIRECT_URI.to_string(),
            scopes: DEFAULT_SCOPES.to_string(),
            api_base_url: DEFAULT_API_BASE_URL.to_string(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("vk-rust-linux");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".config").join("vk-rust-linux")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}
pub fn token_path() -> PathBuf {
    config_dir().join("token.json")
}

impl Config {
    pub fn load() -> Self {
        let mut cfg = std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
            .unwrap_or_default();
        // 环境变量优先
        if let Ok(v) = std::env::var("VK_CLIENT_ID") {
            if !v.trim().is_empty() {
                cfg.client_id = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("VK_API_BASE_URL") {
            if let Ok(valid) = validate_api_base_url(&v) {
                cfg.api_base_url = valid;
            }
        }
        if let Ok(v) = std::env::var("VK_REDIRECT_URI") {
            if !v.trim().is_empty() {
                cfg.redirect_uri = v.trim().to_string();
            }
        }
        cfg
    }

    pub fn save(&self) -> VkResult<()> {
        write_private(&config_path(), &serde_json::to_string_pretty(self).unwrap())
    }

    pub fn parse_client_id(&self) -> VkResult<u64> {
        self.client_id
            .trim()
            .parse::<u64>()
            .map_err(|_| VkError::Config("client_id 不是数字：请在 dev.vk.com 建应用后把数字 ID 填进设置，或改用粘贴令牌".into()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredToken {
    pub access_token: String,
    #[serde(default)]
    pub user_id: Option<i64>,
    #[serde(default)]
    pub expires_at_unix: Option<i64>,
}

impl StoredToken {
    pub fn load() -> Option<Self> {
        crate::token_store::load_token(&config_dir(), true)
    }
    /// 保存到 keyring（优先）或 0600 文件（回退），返回实际后端说明。
    pub fn save(&self) -> VkResult<crate::token_store::StorageBackend> {
        crate::token_store::save_token(&config_dir(), self, true)
    }
    pub fn clear() {
        crate::token_store::clear_token(&config_dir(), true);
    }
    pub fn is_expired(&self) -> bool {
        match self.expires_at_unix {
            Some(exp) if exp > 0 => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                now >= exp
            }
            _ => false,
        }
    }
}

pub fn write_private(path: &PathBuf, content: &str) -> VkResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| VkError::Io(format!("创建配置目录失败：{e}")))?;
    }
    std::fs::write(path, content).map_err(|e| VkError::Io(format!("写入 {} 失败：{e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_scopes_and_redirect() {
        let c = Config::default();
        assert!(c.redirect_uri.contains("127.0.0.1"));
        assert!(c.scopes.contains("wall"));
        assert!(c.scopes.contains("audio"));
        assert!(c.client_id.is_empty());
    }

    #[test]
    fn client_id_parse() {
        let mut c = Config::default();
        c.client_id = " 1234567 ".into();
        assert_eq!(c.parse_client_id().unwrap(), 1234567);
        c.client_id = "abc".into();
        assert!(c.parse_client_id().is_err());
    }

    #[test]
    fn token_expiry() {
        let mut t = StoredToken::default();
        assert!(!t.is_expired());
        t.expires_at_unix = Some(1);
        assert!(t.is_expired());
        t.expires_at_unix = Some(4_102_444_800); // 2100
        assert!(!t.is_expired());
    }
}

#[cfg(test)]
mod api_base_tests {
    use super::*;
    #[test]
    fn api_base_validation() {
        assert!(validate_api_base_url("https://api.vk.ru").is_ok());
        assert!(validate_api_base_url("http://127.0.0.1:18080").is_ok());
        assert!(validate_api_base_url("http://localhost:18080/").is_ok());
        assert!(validate_api_base_url("https://evil.example.com").is_err());
        assert!(validate_api_base_url("http://api.vk.ru").is_err());
    }
}

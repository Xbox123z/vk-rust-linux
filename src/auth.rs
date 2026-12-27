use crate::config::StoredToken;
use crate::error::{VkError, VkResult};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

pub const AUTHORIZE_URL: &str = "https://oauth.vk.ru/authorize";
pub const TOKEN_URL: &str = "https://oauth.vk.ru/access_token";
/// VK 官方注册入口（手机号验证等流程都在官方页面完成）。
pub const REGISTER_URL: &str = "https://vk.ru/join";
pub const LOGIN_HOME_URL: &str = "https://vk.ru/";

/// 构造 OAuth 授权 URL（Authorization Code Flow，系统浏览器打开官方登录页）。
pub fn build_authorize_url(client_id: u64, redirect_uri: &str, scopes: &str, state: &str) -> String {
    let mut url = url::Url::parse(AUTHORIZE_URL).expect("static url");
    url.query_pairs_mut()
        .append_pair("client_id", &client_id.to_string())
        .append_pair("display", "page")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", scopes)
        .append_pair("response_type", "code")
        .append_pair("v", crate::api::API_VERSION)
        .append_pair("state", state);
    url.to_string()
}

pub fn random_state() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}{:x}", nanos, std::process::id())
}

/// 用系统默认浏览器打开 URL（xdg-open）。绝不在客户端内嵌登录表单。
pub fn open_in_system_browser(url: &str) -> VkResult<()> {
    let status = std::process::Command::new("xdg-open")
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| VkError::Io(format!("无法启动系统浏览器 (xdg-open)：{e}。请手动复制链接到浏览器打开")))?;
    let _ = status;
    Ok(())
}

/// 解析回调请求行，如 `GET /callback?code=xxx&state=yyy HTTP/1.1`
pub fn parse_callback_request_line(line: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let path = line.split_whitespace().nth(1)?;
    let full = format!("http://127.0.0.1{path}");
    let parsed = url::Url::parse(&full).ok()?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.to_string()),
            "state" => state = Some(v.to_string()),
            "error" | "error_description" => error = Some(v.to_string()),
            _ => {}
        }
    }
    Some((code, state, error))
}

/// 在 127.0.0.1:port 上等待一次 OAuth 回调，返回 code。超时返回错误。
pub fn wait_for_callback(port: u16, expected_state: &str, timeout: Duration) -> VkResult<String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| VkError::Io(format!("本地回调端口 {port} 监听失败：{e}（可能被占用，换端口或用粘贴令牌）")))?;
    listener.set_nonblocking(true).ok();
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() > deadline {
            return Err(VkError::Auth("等待浏览器授权回调超时：请确认已在官方页面完成登录，或改用粘贴令牌".into()));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("").to_string();
                let parsed = parse_callback_request_line(&first_line);
                let (code, state, error) = match parsed {
                    Some(t) => t,
                    None => continue,
                };
                let html = "<!doctype html><html lang=\"zh\"><meta charset=\"utf-8\"><body style=\"font-family:sans-serif;text-align:center;padding:3em\"><h2>授权已收到</h2><p>可以关闭这个页面，回到 VK Rust Linux 客户端。</p></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes());
                if let Some(err) = error {
                    return Err(VkError::Auth(format!("官方授权页返回错误：{err}")));
                }
                if let Some(s) = &state {
                    if s != expected_state {
                        return Err(VkError::Auth("回调 state 不匹配，已拒绝（防 CSRF）".into()));
                    }
                }
                return code.ok_or_else(|| VkError::Auth("回调里没有 code 参数".into()));
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => return Err(VkError::Io(format!("回调监听出错：{e}"))),
        }
    }
}

/// 用 code 换 access_token。需要应用的 client_secret（只存本机）。
/// 没有 secret 时不要硬闯，界面会提示改用粘贴令牌兜底。
pub fn exchange_code_for_token(
    client_id: u64,
    client_secret: &str,
    redirect_uri: &str,
    code: &str,
) -> VkResult<StoredToken> {
    exchange_code_for_token_at(TOKEN_URL, client_id, client_secret, redirect_uri, code)
}

/// 同上，但令牌端点可配置（仅官方或本机 mock，由调用方按 validate_api_base_url 规则构造）。
pub fn exchange_code_for_token_at(
    token_url: &str,
    client_id: u64,
    client_secret: &str,
    redirect_uri: &str,
    code: &str,
) -> VkResult<StoredToken> {
    if client_secret.trim().is_empty() {
        return Err(VkError::Auth(
            "缺少 client_secret，无法用 code 换令牌：请在设置里填入你自己应用的 secret（只存本机 0600 文件），或改用粘贴已有 access token".into(),
        ));
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent(crate::api::USER_AGENT)
        .build();
    let resp = agent.post(token_url).send_form(&[
        ("client_id", &client_id.to_string()),
        ("client_secret", client_secret),
        ("redirect_uri", redirect_uri),
        ("code", code),
    ]);
    let body: serde_json::Value = match resp {
        Ok(r) => r.into_json().map_err(|e| VkError::Parse(format!("令牌响应解析失败：{e}")))?,
        Err(ureq::Error::Status(_, r)) => {
            let v: serde_json::Value = r.into_json().unwrap_or_default();
            let msg = v
                .get("error_description")
                .or_else(|| v.get("error"))
                .and_then(|x| x.as_str())
                .unwrap_or("换令牌被拒绝")
                .to_string();
            return Err(VkError::Auth(msg));
        }
        Err(e) => return Err(VkError::Network(e.to_string())),
    };
    parse_token_body(&body)
}

pub fn parse_token_body(body: &serde_json::Value) -> VkResult<StoredToken> {
    let token = body
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| VkError::Auth("令牌响应里没有 access_token".into()))?
        .to_string();
    let user_id = body.get("user_id").and_then(|v| v.as_i64());
    let expires_in = body.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(0);
    let expires_at = if expires_in > 0 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Some(now + expires_in)
    } else {
        None
    };
    Ok(StoredToken { access_token: token, user_id, expires_at_unix: expires_at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_shape() {
        let u = build_authorize_url(1234567, "http://127.0.0.1:8765/callback", "wall,friends", "st42");
        assert!(u.starts_with("https://oauth.vk.ru/authorize?"));
        assert!(u.contains("client_id=1234567"));
        assert!(u.contains("response_type=code"));
        assert!(u.contains("state=st42"));
        assert!(u.contains("scope=wall%2Cfriends"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A8765%2Fcallback"));
    }

    #[test]
    fn callback_parse() {
        let (code, state, err) =
            parse_callback_request_line("GET /callback?code=abc123&state=st42 HTTP/1.1").unwrap();
        assert_eq!(code.as_deref(), Some("abc123"));
        assert_eq!(state.as_deref(), Some("st42"));
        assert!(err.is_none());
        let (c2, _, e2) =
            parse_callback_request_line("GET /callback?error=access_denied HTTP/1.1").unwrap();
        assert!(c2.is_none());
        assert_eq!(e2.as_deref(), Some("access_denied"));
    }

    #[test]
    fn token_body_parse() {
        let t = parse_token_body(&serde_json::json!({"access_token": "tok", "user_id": 99, "expires_in": 86400})).unwrap();
        assert_eq!(t.user_id, Some(99));
        assert!(t.expires_at_unix.is_some());
        assert!(parse_token_body(&serde_json::json!({"error": "x"})).is_err());
    }
}

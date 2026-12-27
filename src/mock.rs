//! 本地 mock VK API 服务（仅 127.0.0.1，本地自测用）。
//! 按 api.vk.ru 真实响应格式实现主要方法与风控错误码，不连外网、不涉及任何真实账号。
//! 客户端默认仍连官方 https://api.vk.ru；只有显式配置本地 mock 地址时才用它。

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct MockServer {
    pub base_url: String,
    stop: Arc<AtomicBool>,
}

impl MockServer {
    pub fn start(port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let addr = listener.local_addr()?;
        let base_url = format!("http://127.0.0.1:{}", addr.port());
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let base2 = base_url.clone();
        std::thread::spawn(move || {
            listener.set_nonblocking(true).ok();
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let base = base2.clone();
                        std::thread::spawn(move || handle(stream, &base));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self { base_url, stop })
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                // 按字节算长度（图片上传是二进制 multipart，不能用 lossy 文本长度）
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&buf[..pos]);
                    let content_len = headers
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if buf.len() >= pos + 4 + content_len {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

fn form_params(body: &str) -> Vec<(String, String)> {
    url::form_urlencoded::parse(body.as_bytes())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn error_body(code: i64, msg: &str) -> Value {
    json!({"error": {"error_code": code, "error_msg": msg, "request_params": []}})
}

/// 纯函数：按方法名生成 mock 响应体（便于单测）。
pub fn mock_method_response(method: &str, params: &[(String, String)], base_url: &str) -> Value {
    if let Some(code) = param(params, "mock_error").and_then(|v| v.parse::<i64>().ok()) {
        return error_body(code, "mock forced error");
    }
    let resp = match method {
        "users.get" => crate::demo::users_get_me(),
        "newsfeed.get" => crate::demo::newsfeed_get(),
        "friends.get" => crate::demo::friends_get(),
        "groups.get" => crate::demo::groups_get(),
        "messages.getConversations" => crate::demo::messages_get_conversations(),
        "messages.getHistory" => crate::demo::messages_get_history(
            param(params, "peer_id").and_then(|v| v.parse().ok()).unwrap_or(0),
        ),
        "messages.send" => {
            let peer_ok = param(params, "peer_id").and_then(|v| v.parse::<i64>().ok()).map(|p| p != 0).unwrap_or(false);
            let msg_ok = param(params, "message").map(|m| !m.trim().is_empty()).unwrap_or(false);
            let random_ok = param(params, "random_id").and_then(|v| v.parse::<i64>().ok()).map(|r| r > 0).unwrap_or(false);
            if !peer_ok || !msg_ok || !random_ok {
                return error_body(100, "One of the parameters specified was missing or invalid (mock)");
            }
            json!(91001)
        }
        "users.search" => crate::demo::users_search(param(params, "q").unwrap_or("")),
        "wall.post" => {
            let has_text = param(params, "message").map(|m| !m.trim().is_empty()).unwrap_or(false);
            let has_att = param(params, "attachments").map(|a| a.starts_with("photo")).unwrap_or(false);
            if !has_text && !has_att {
                return error_body(100, "message and attachments are empty (mock)");
            }
            json!({"post_id": 999})
        }
        "wall.getComments" => crate::demo::wall_get_comments(
            param(params, "owner_id").and_then(|v| v.parse().ok()).unwrap_or(0),
            param(params, "post_id").and_then(|v| v.parse().ok()).unwrap_or(0),
        ),
        "wall.createComment" => json!({"comment_id": 8001}),
        "messages.getLongPollServer" => crate::demo::long_poll_server(base_url),
        "likes.add" => json!({"likes": 43}),
        "likes.delete" => json!({"likes": 42}),
        "likes.isLiked" => json!({"liked": 0, "copied": 0}),
        "notifications.get" => crate::demo::notifications_get(),
        "video.get" => crate::demo::video_get(),
        "audio.get" => crate::demo::audio_get(),
        "photos.getAlbums" => crate::demo::photos_get_albums(),
        "photos.getAll" => crate::demo::photos_get_all(),
        "status.get" => crate::demo::status_get(),
        "status.set" => {
            if param(params, "text").map(|t| t.chars().count() > 140).unwrap_or(false) {
                return error_body(100, "status too long (mock)");
            }
            json!(1)
        }
        "photos.getWallUploadServer" => json!({
            "album_id": -6, "user_id": 100000001,
            "upload_url": format!("{base_url}/upload/photo")
        }),
        "photos.saveWallPhoto" => {
            let ok = param(params, "server").and_then(|v| v.parse::<i64>().ok()).is_some()
                && param(params, "photo").map(|p| !p.is_empty()).unwrap_or(false)
                && param(params, "hash").map(|h| !h.is_empty()).unwrap_or(false);
            if !ok {
                return error_body(100, "One of the parameters specified was missing or invalid (mock)");
            }
            json!([{"id": 457239999, "owner_id": 100000001, "album_id": -6,
                    "text": param(params, "caption").unwrap_or("")}])
        }
        _ => return error_body(3, "Unknown method passed (mock)"),
    };
    json!({"response": resp})
}

fn handle(mut stream: TcpStream, base_url: &str) {
    let req = read_request(&mut stream);
    let first = req.lines().next().unwrap_or("").to_string();
    let mut parts = first.split_whitespace();
    let verb = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/").to_string();
    let body = req.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    let auth_ok = req
        .lines()
        .any(|l| l.to_lowercase().starts_with("authorization: bearer ") && !l.to_lowercase().contains("bearer bad"));

    let payload: Value = if verb == "POST" && path.starts_with("/method/") {
        let method = path.trim_start_matches("/method/").split('?').next().unwrap_or("");
        if !auth_ok {
            error_body(5, "User authorization failed (mock)")
        } else {
            mock_method_response(method, &form_params(&body), base_url)
        }
    } else if verb == "POST" && path.starts_with("/access_token") {
        let params = form_params(&body);
        if param(&params, "code") == Some("mock-code") {
            json!({"access_token": "mock-access-token-for-local-test", "expires_in": 86400, "user_id": 100000001})
        } else {
            json!({"error": "invalid_grant", "error_description": "mock: bad code"})
        }
    } else if verb == "POST" && path.starts_with("/upload/photo") {
        // 模拟 VK 上传地址：校验 multipart 里有 photo 文件字段（不带 Authorization）
        if body.contains("name=\"photo\"") && body.contains("filename=\"") {
            json!({"server": 123, "photo": "mock-photo-data", "hash": "mockhash"})
        } else {
            error_body(100, "mock upload: missing photo field")
        }
    } else if verb == "GET" && path.starts_with("/longpoll") {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let query = path.split('?').nth(1).unwrap_or("");
        let params = form_params(query);
        let ts = param(&params, "ts").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1000);
        crate::demo::long_poll_updates(ts)
    } else {
        error_body(3, "mock: unknown path")
    };

    let text = payload.to_string();
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        text.len(),
        text
    );
    let _ = stream.write_all(resp.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_methods_and_errors() {
        let r = mock_method_response("users.get", &[], "http://127.0.0.1:1");
        assert_eq!(r["response"][0]["id"], 100000001);
        let e = mock_method_response(
            "newsfeed.get",
            &[("mock_error".into(), "14".into())],
            "http://127.0.0.1:1",
        );
        assert_eq!(e["error"]["error_code"], 14);
        assert_eq!(mock_method_response("likes.add", &[], "http://127.0.0.1:1")["response"]["likes"], 43);
        assert_eq!(mock_method_response("likes.isLiked", &[], "http://127.0.0.1:1")["response"]["liked"], 0);
        assert_eq!(mock_method_response("notifications.get", &[], "http://127.0.0.1:1")["response"]["count"], 3);
        assert_eq!(mock_method_response("video.get", &[], "http://127.0.0.1:1")["response"]["count"], 3);
        assert_eq!(mock_method_response("audio.get", &[], "http://127.0.0.1:1")["response"]["count"], 3);
        assert_eq!(mock_method_response("photos.getAlbums", &[], "http://127.0.0.1:1")["response"]["count"], 3);
        assert_eq!(mock_method_response("photos.getAll", &[], "http://127.0.0.1:1")["response"]["count"], 3);
        assert!(mock_method_response("status.get", &[], "http://127.0.0.1:1")["response"]["text"].as_str().unwrap().contains("演示"));
        assert_eq!(mock_method_response("status.set", &[("text".into(), "hi".into())], "http://127.0.0.1:1")["response"], 1);
        let up = mock_method_response("photos.getWallUploadServer", &[], "http://127.0.0.1:9");
        assert_eq!(up["response"]["upload_url"], "http://127.0.0.1:9/upload/photo");
        let saved = mock_method_response("photos.saveWallPhoto", &[("server".into(), "123".into()), ("photo".into(), "mock-photo-data".into()), ("hash".into(), "mockhash".into())], "http://127.0.0.1:1");
        assert_eq!(saved["response"][0]["id"], 457239999);
        assert_eq!(mock_method_response("photos.saveWallPhoto", &[], "http://127.0.0.1:1")["error"]["error_code"], 100);
        assert_eq!(mock_method_response("messages.getHistory", &[("peer_id".into(), "100000002".into())], "http://127.0.0.1:1")["response"]["count"], 3);
        let sent = mock_method_response("messages.send", &[("peer_id".into(), "100000002".into()), ("random_id".into(), "42".into()), ("message".into(), "hi".into())], "http://127.0.0.1:1");
        assert_eq!(sent["response"], 91001);
        let bad_send = mock_method_response("messages.send", &[("peer_id".into(), "0".into())], "http://127.0.0.1:1");
        assert_eq!(bad_send["error"]["error_code"], 100);
        let u = mock_method_response("nope.method", &[], "http://127.0.0.1:1");
        assert_eq!(u["error"]["error_code"], 3);
    }
}

use crate::error::{VkError, VkResult};
use crate::rate_limit::RateLimiter;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub const API_BASE: &str = "https://api.vk.ru/method";
pub const OFFICIAL_BASE_URL: &str = "https://api.vk.ru";
pub const API_VERSION: &str = "5.199";
pub const USER_AGENT: &str = concat!("vk-rust-linux/", env!("CARGO_PKG_VERSION"), " (Linux; Rust; official VK API client)");

#[derive(Clone)]
pub struct ApiClient {
    token: String,
    base_url: String,
    limiter: Arc<RateLimiter>,
    agent: ureq::Agent,
}

impl ApiClient {
    pub fn new(token: String) -> Self {
        Self::with_base_url(token, OFFICIAL_BASE_URL)
    }

    /// base_url 默认官方 https://api.vk.ru；本地自测可传 http://127.0.0.1:端口（mock）。
    /// 调用方须先经 config::validate_api_base_url 校验，防止令牌发往第三方。
    pub fn with_base_url(token: String, base_url: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .build();
        Self {
            token,
            base_url: base_url.trim_end_matches('/').to_string(),
            limiter: Arc::new(RateLimiter::default_user_token()),
            agent,
        }
    }

    pub fn is_mock(&self) -> bool {
        self.base_url.contains("127.0.0.1") || self.base_url.contains("localhost")
    }

    /// 通用方法调用。params 为 (键, 值) 列表。
    /// - 限速 2.5 请求/秒
    /// - 网络错误指数退避重试最多 2 次
    /// - API 错误（含 6/9/14/17/29 风控类）不重试，直接返回中文提示
    pub fn call(&self, method: &str, params: &[(&str, String)]) -> VkResult<Value> {
        let url = format!("{}/method/{method}", self.base_url);
        let mut last_err: Option<VkError> = None;
        for attempt in 0..3u32 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(500 * 2u64.pow(attempt)));
            }
            self.limiter.acquire();
            let mut form: Vec<(&str, &str)> = vec![("v", API_VERSION)];
            for (k, v) in params {
                form.push((k, v.as_str()));
            }
            let resp = self
                .agent
                .post(&url)
                .set("Authorization", &format!("Bearer {}", self.token))
                .send_form(&form);
            match resp {
                Ok(r) => {
                    let body: Value = r
                        .into_json()
                        .map_err(|e| VkError::Parse(format!("JSON 解析失败：{e}")))?;
                    return parse_api_body(body);
                }
                Err(ureq::Error::Status(code, r)) => {
                    // 尝试解析 VK 错误体
                    if let Ok(body) = r.into_json::<Value>() {
                        return parse_api_body(body);
                    }
                    return Err(VkError::Network(format!("HTTP {code}")));
                }
                Err(e) => {
                    last_err = Some(VkError::Network(e.to_string()));
                    continue;
                }
            }
        }
        Err(last_err.unwrap_or_else(|| VkError::Network("未知网络错误".into())))
    }

    pub fn users_get_me(&self) -> VkResult<Value> {
        self.call(
            "users.get",
            &[("fields", "screen_name,status,photo_200,online,city,followers_count".to_string())],
        )
    }

    pub fn newsfeed_get(&self, count: u32) -> VkResult<Value> {
        self.call(
            "newsfeed.get",
            &[("count", count.to_string()), ("filters", "post".to_string())],
        )
    }

    pub fn friends_get(&self, count: u32) -> VkResult<Value> {
        self.call(
            "friends.get",
            &[
                ("count", count.to_string()),
                ("order", "hints".to_string()),
                ("fields", "screen_name,online,photo_100".to_string()),
            ],
        )
    }

    pub fn groups_get(&self, count: u32) -> VkResult<Value> {
        self.call(
            "groups.get",
            &[("count", count.to_string()), ("extended", "1".to_string()), ("fields", "members_count".to_string())],
        )
    }

    pub fn messages_get_conversations(&self, count: u32) -> VkResult<Value> {
        self.call("messages.getConversations", &[("count", count.to_string())])
    }

    /// 会话历史（messages.getHistory, rev=1 按时间正序）。权限受限时如实报错降级。
    pub fn messages_get_history(&self, peer_id: i64, count: u32) -> VkResult<Value> {
        if peer_id == 0 {
            return Err(VkError::Config("会话 peer_id 无效".into()));
        }
        self.call(
            "messages.getHistory",
            &[
                ("peer_id", peer_id.to_string()),
                ("count", count.to_string()),
                ("rev", "1".to_string()),
                ("extended", "1".to_string()),
                ("fields", "photo_100".to_string()),
            ],
        )
    }

    /// 发送消息（messages.send）。random_id 防重复发送；响应为新消息 id（整数）。
    /// 调用方须先经界面确认框防误发；风控错误不重试（call 层已保证）。
    pub fn messages_send(&self, peer_id: i64, message: &str) -> VkResult<Value> {
        if peer_id == 0 {
            return Err(VkError::Config("会话 peer_id 无效".into()));
        }
        if message.trim().is_empty() {
            return Err(VkError::Config("消息内容为空".into()));
        }
        self.call(
            "messages.send",
            &[
                ("peer_id", peer_id.to_string()),
                ("random_id", generate_random_id().to_string()),
                ("message", message.to_string()),
            ],
        )
    }

    pub fn wall_post(&self, message: &str) -> VkResult<Value> {
        self.wall_post_with_attachments(message, None)
    }

    /// 发帖（可带附件，如图片上传得到的 "photo{owner}_{id}"）。
    /// 文字与附件至少有一项；调用方须先经界面确认框防误发。
    pub fn wall_post_with_attachments(&self, message: &str, attachments: Option<&str>) -> VkResult<Value> {
        let att = attachments.map(str::trim).filter(|s| !s.is_empty());
        if message.trim().is_empty() && att.is_none() {
            return Err(VkError::Config("帖子内容为空".into()));
        }
        let mut params = vec![("message", message.to_string())];
        if let Some(a) = att {
            params.push(("attachments", a.to_string()));
        }
        self.call("wall.post", &params)
    }

    pub fn wall_get_comments(&self, owner_id: i64, post_id: i64, count: u32) -> VkResult<Value> {
        self.call(
            "wall.getComments",
            &[
                ("owner_id", owner_id.to_string()),
                ("post_id", post_id.to_string()),
                ("count", count.to_string()),
                ("extended", "1".to_string()),
                ("fields", "photo_100".to_string()),
            ],
        )
    }

    pub fn wall_create_comment(&self, owner_id: i64, post_id: i64, message: &str) -> VkResult<Value> {
        if message.trim().is_empty() {
            return Err(VkError::Config("评论内容为空".into()));
        }
        self.call(
            "wall.createComment",
            &[
                ("owner_id", owner_id.to_string()),
                ("post_id", post_id.to_string()),
                ("message", message.to_string()),
            ],
        )
    }

    pub fn messages_get_long_poll_server(&self) -> VkResult<Value> {
        self.call("messages.getLongPollServer", &[("lp_version", "3".to_string())])
    }

    /// Long Poll a_check：server 来自 getLongPollServer 响应。
    /// 安全校验：只允许 https 且域名以 .vk.ru/.vk.com 结尾，或本机 mock。
    pub fn long_poll_check(&self, server: &str, key: &str, ts: i64) -> VkResult<Value> {
        let url = build_long_poll_url(server, key, ts)?;
        self.limiter.acquire();
        let resp = self.agent.get(&url).call().map_err(|e| VkError::Network(e.to_string()))?;
        resp.into_json().map_err(|e| VkError::Parse(format!("Long Poll 响应解析失败：{e}")))
    }

    /// 点赞帖子（likes.add, type=post）。响应 {"likes": 总数}。
    pub fn likes_add_post(&self, owner_id: i64, post_id: i64) -> VkResult<Value> {
        self.call("likes.add", &[("type", "post".to_string()), ("owner_id", owner_id.to_string()), ("item_id", post_id.to_string())])
    }

    /// 取消点赞（likes.delete, type=post）。响应 {"likes": 总数}。
    pub fn likes_delete_post(&self, owner_id: i64, post_id: i64) -> VkResult<Value> {
        self.call("likes.delete", &[("type", "post".to_string()), ("owner_id", owner_id.to_string()), ("item_id", post_id.to_string())])
    }

    /// 是否已点赞（likes.isLiked）。响应 {"liked": 0/1, "copied": 0/1}。
    pub fn likes_is_liked_post(&self, owner_id: i64, post_id: i64) -> VkResult<Value> {
        self.call("likes.isLiked", &[("type", "post".to_string()), ("owner_id", owner_id.to_string()), ("item_id", post_id.to_string())])
    }

    /// 通知列表（notifications.get, 只读）。第三方权限不足时如实报错降级。
    pub fn notifications_get(&self, count: u32) -> VkResult<Value> {
        self.call("notifications.get", &[("count", count.to_string()), ("extended", "1".to_string())])
    }

    /// 我的视频列表（video.get, 只读）。播放走官方页面（player/视频页链接在浏览器打开），
    /// 本客户端不下载/转存视频；权限不足时如实报错降级。
    pub fn video_get(&self, count: u32) -> VkResult<Value> {
        self.call("video.get", &[("count", count.to_string()), ("extended", "1".to_string())])
    }

    /// 我的音乐列表（audio.get, 只读）。平台对第三方音乐权限限制很严，权限不足时如实报错降级；
    /// 播放走官方页面，本客户端不下载/转存音频，也不使用响应里的流媒体 url。
    pub fn audio_get(&self, count: u32) -> VkResult<Value> {
        self.call("audio.get", &[("count", count.to_string())])
    }

    /// 我的相册列表（photos.getAlbums, 只读, need_covers=1 带封面）。
    pub fn photos_get_albums(&self) -> VkResult<Value> {
        self.call("photos.getAlbums", &[("need_covers", "1".to_string()), ("photo_sizes", "1".to_string())])
    }

    /// 我的全部照片（photos.getAll, 只读）。extended=1 带点赞数；权限不足时如实报错降级。
    pub fn photos_get_all(&self, count: u32) -> VkResult<Value> {
        self.call("photos.getAll", &[("count", count.to_string()), ("extended", "1".to_string()), ("photo_sizes", "1".to_string())])
    }

    /// 我的当前状态（status.get, 只读）。响应 {"text": "..."}。
    pub fn status_get(&self) -> VkResult<Value> {
        self.call("status.get", &[])
    }

    /// 设置我的状态（status.set）。空字符串表示清空；调用方须先经界面确认。
    /// 本地先校验长度（VK 状态上限约 140 字），超限不发请求。
    pub fn status_set(&self, text: &str) -> VkResult<Value> {
        let text = text.trim();
        if text.chars().count() > 140 {
            return Err(VkError::Config("状态太长：最多 140 字，请缩短后再保存".into()));
        }
        self.call("status.set", &[("text", text.to_string())])
    }

    /// 图片上传第一步：拿墙上照片上传地址（photos.getWallUploadServer）。
    pub fn photos_get_wall_upload_server(&self) -> VkResult<Value> {
        self.call("photos.getWallUploadServer", &[])
    }

    /// 图片上传第二步：把图片字节 multipart POST 到上传地址（字段名 photo）。
    /// 安全校验：上传地址只允许 https 且域名在 vk.ru/vk.com 官方范围，或本机 mock，
    /// 防止响应被篡改时把本地文件发往第三方；不带 Authorization 头（上传地址自带签名参数）。
    pub fn upload_photo_bytes(&self, upload_url: &str, filename: &str, bytes: &[u8]) -> VkResult<Value> {
        validate_upload_url(upload_url)?;
        let (content_type, safe_name) = validate_image_bytes(filename, bytes)?;
        let boundary = format!("----vk-rust-linux-{}", generate_random_id());
        let body = build_multipart_body(&boundary, &safe_name, content_type, bytes);
        self.limiter.acquire();
        let resp = self
            .agent
            .post(upload_url)
            .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .send_bytes(&body);
        match resp {
            Ok(r) => r.into_json().map_err(|e| VkError::Parse(format!("上传响应解析失败：{e}"))),
            Err(ureq::Error::Status(code, r)) => {
                if let Ok(body) = r.into_json::<Value>() {
                    if body.get("error").is_some() {
                        return parse_api_body(body);
                    }
                }
                Err(VkError::Network(format!("图片上传 HTTP {code}")))
            }
            Err(e) => Err(VkError::Network(format!("图片上传失败：{e}"))),
        }
    }

    /// 图片上传第三步：保存上传结果（photos.saveWallPhoto），响应为照片对象数组。
    pub fn photos_save_wall_photo(&self, server: i64, photo: &str, hash: &str, caption: &str) -> VkResult<Value> {
        if photo.is_empty() || hash.is_empty() {
            return Err(VkError::Config("上传结果缺少 photo/hash，无法保存".into()));
        }
        let mut params = vec![
            ("server", server.to_string()),
            ("photo", photo.to_string()),
            ("hash", hash.to_string()),
        ];
        if !caption.trim().is_empty() {
            params.push(("caption", caption.to_string()));
        }
        self.call("photos.saveWallPhoto", &params)
    }

    /// 图片上传全链路：getWallUploadServer → multipart 上传 → saveWallPhoto，
    /// 返回可直接用于 wall.post attachments 的 "photo{owner}_{id}"。
    /// 任一步风控/权限错误都直接返回（call 层不重试），不硬闯。
    pub fn upload_wall_photo(&self, filename: &str, bytes: &[u8], caption: &str) -> VkResult<String> {
        // 先本地校验图片，避免无效文件白跑一次请求
        validate_image_bytes(filename, bytes)?;
        let server_info = self.photos_get_wall_upload_server()?;
        let upload_url = server_info
            .get("upload_url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| VkError::Parse("getWallUploadServer 响应缺少 upload_url".into()))?;
        let uploaded = self.upload_photo_bytes(upload_url, filename, bytes)?;
        let (server, photo, hash) = parse_upload_response(&uploaded)?;
        let saved = self.photos_save_wall_photo(server, &photo, &hash, caption)?;
        parse_saved_photo_attachment(&saved)
            .ok_or_else(|| VkError::Parse("saveWallPhoto 响应缺少照片 id/owner_id".into()))
    }

    pub fn users_search(&self, query: &str, count: u32) -> VkResult<Value> {
        if query.trim().is_empty() {
            return Err(VkError::Config("搜索关键词为空".into()));
        }
        self.call(
            "users.search",
            &[
                ("q", query.to_string()),
                ("count", count.to_string()),
                ("fields", "screen_name,online,photo_100,city".to_string()),
            ],
        )
    }
}

/// messages.send 的 random_id：正 i32 范围内由纳秒时间+进程号混合生成，防重复发送。
pub fn generate_random_id() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mixed = nanos ^ ((std::process::id() as u64) << 32) ^ (nanos >> 32);
    ((mixed % 2_147_483_646) + 1) as i64
}

/// 解析 VK API 响应体：{"response": ...} 或 {"error": {"error_code":..,"error_msg":..}}
pub fn parse_api_body(body: Value) -> VkResult<Value> {
    if let Some(err) = body.get("error") {
        let code = err.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
        let msg = err
            .get("error_msg")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown error")
            .to_string();
        return Err(VkError::Api { code, message: msg });
    }
    match body.get("response") {
        Some(r) => Ok(r.clone()),
        None => Err(VkError::Parse(format!("响应缺少 response 字段：{}", crate::models::truncate(&body.to_string(), 160)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_success_body() {
        let v = parse_api_body(json!({"response": [{"id": 1}]})).unwrap();
        assert_eq!(v[0]["id"], 1);
    }

    #[test]
    fn parse_error_body() {
        let e = parse_api_body(json!({"error": {"error_code": 5, "error_msg": "User authorization failed"}})).unwrap_err();
        assert!(e.user_message_zh().contains("重新登录"));
        assert!(!e.must_stop());
        let e2 = parse_api_body(json!({"error": {"error_code": 14, "error_msg": "Captcha needed"}})).unwrap_err();
        assert!(e2.must_stop());
    }

    #[test]
    fn random_id_positive_i32() {
        for _ in 0..100 {
            let id = generate_random_id();
            assert!(id > 0 && id <= 2_147_483_647);
        }
    }

    #[test]
    fn parse_missing_response() {
        assert!(parse_api_body(json!({"foo": 1})).is_err());
    }
}

/// 构造 Long Poll a_check URL 并校验 server 来源（防令牌/key 被发往第三方）。
pub fn build_long_poll_url(server: &str, key: &str, ts: i64) -> VkResult<String> {
    let base = if server.starts_with("http://") || server.starts_with("https://") {
        server.to_string()
    } else {
        format!("https://{server}")
    };
    let parsed = url::Url::parse(&base).map_err(|_| VkError::Parse(format!("Long Poll server 无效：{server}")))?;
    let host = parsed.host_str().unwrap_or("");
    let is_local = host == "127.0.0.1" || host == "localhost";
    let is_vk = parsed.scheme() == "https" && (host.ends_with(".vk.ru") || host.ends_with(".vk.com"));
    if !is_local && !is_vk {
        return Err(VkError::Config(format!(
            "Long Poll server 域名不在 VK 官方范围，已拒绝连接：{host}"
        )));
    }
    let mut u = parsed;
    u.query_pairs_mut()
        .append_pair("act", "a_check")
        .append_pair("key", key)
        .append_pair("ts", &ts.to_string())
        .append_pair("wait", "25")
        .append_pair("mode", "2")
        .append_pair("version", "3");
    Ok(u.to_string())
}

/// 解析 Long Poll 更新事件为中文行（只处理新消息事件 code=4，其余计数）。
pub fn format_long_poll_updates(body: &Value) -> (Option<i64>, Vec<String>) {
    let ts = body.get("ts").and_then(|v| v.as_i64());
    let mut lines = Vec::new();
    if let Some(updates) = body.get("updates").and_then(|v| v.as_array()) {
        for u in updates {
            if let Some(arr) = u.as_array() {
                if arr.first().and_then(|v| v.as_i64()) == Some(4) {
                    let peer = arr.get(3).and_then(|v| v.as_i64()).unwrap_or(0);
                    let text = arr.get(5).and_then(|v| v.as_str()).unwrap_or("");
                    lines.push(format!("[新消息 · 对方 {peer}] {}", crate::models::truncate(text, 120)));
                }
            }
        }
    }
    (ts, lines)
}

#[cfg(test)]
mod long_poll_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn long_poll_url_validation() {
        assert!(build_long_poll_url("imv4.vk.com", "k", 1).unwrap().contains("act=a_check"));
        assert!(build_long_poll_url("http://127.0.0.1:18080/longpoll", "k", 1).is_ok());
        assert!(build_long_poll_url("https://evil.example.com", "k", 1).is_err());
        assert!(build_long_poll_url("http://imv4.vk.com", "k", 1).is_err());
    }

    #[test]
    fn long_poll_updates_parse() {
        let (ts, lines) = format_long_poll_updates(&json!({"ts": 1001, "updates": [[4, 1, 1, 777, 0, "hi", {}], [8, 1, 0]]}));
        assert_eq!(ts, Some(1001));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("777"));
    }
}

/// 校验图片上传地址：只允许 https 且域名为 vk.ru/vk.com 或其子域，或本机 mock。
/// 上传地址来自 API 响应，仍须校验，防止本地文件被发往第三方。
pub fn validate_upload_url(upload_url: &str) -> VkResult<()> {
    let parsed = url::Url::parse(upload_url)
        .map_err(|_| VkError::Parse("上传地址无效".into()))?;
    let host = parsed.host_str().unwrap_or("");
    let is_local = host == "127.0.0.1" || host == "localhost";
    let is_vk = parsed.scheme() == "https"
        && (host == "vk.ru" || host == "vk.com" || host.ends_with(".vk.ru") || host.ends_with(".vk.com"));
    if !is_local && !is_vk {
        return Err(VkError::Config(format!(
            "上传地址域名不在 VK 官方范围，已拒绝上传：{host}"
        )));
    }
    Ok(())
}

/// 本地校验待上传图片：非空、≤50MB、魔数须为 JPEG/PNG/GIF（VK 墙上照片支持格式）。
/// 返回 (Content-Type, 安全文件名)；文件名只保留字母数字与 ._-，防 multipart 头注入。
pub fn validate_image_bytes(filename: &str, bytes: &[u8]) -> VkResult<(&'static str, String)> {
    if bytes.is_empty() {
        return Err(VkError::Config("图片文件为空".into()));
    }
    if bytes.len() > 50 * 1024 * 1024 {
        return Err(VkError::Config("图片太大：超过 50MB，请压缩后再上传".into()));
    }
    let (content_type, ext) = if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ("image/jpeg", "jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        ("image/png", "png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("image/gif", "gif")
    } else {
        return Err(VkError::Config("只支持 JPG/PNG/GIF 图片（按文件内容判断，不是看扩展名）".into()));
    };
    let stem: String = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("photo")
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or("photo")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(40)
        .collect();
    let stem = if stem.is_empty() { "photo".to_string() } else { stem };
    Ok((content_type, format!("{stem}.{ext}")))
}

/// 构造 multipart/form-data 请求体（单个 photo 文件字段）。
pub fn build_multipart_body(boundary: &str, filename: &str, content_type: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 256);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// 解析上传地址返回的 {"server":..,"photo":"..","hash":".."}。
pub fn parse_upload_response(body: &Value) -> VkResult<(i64, String, String)> {
    if body.get("error").is_some() {
        return parse_api_body(body.clone()).map(|_| unreachable!());
    }
    let server = body.get("server").and_then(|v| v.as_i64());
    let photo = body.get("photo").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let hash = body.get("hash").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    match (server, photo, hash) {
        (Some(s), Some(p), Some(h)) => Ok((s, p.to_string(), h.to_string())),
        _ => Err(VkError::Parse("上传响应缺少 server/photo/hash".into())),
    }
}

/// 解析 saveWallPhoto 响应（照片数组或单对象）为 wall.post 附件串 "photo{owner}_{id}"。
pub fn parse_saved_photo_attachment(resp: &Value) -> Option<String> {
    let item = match resp {
        Value::Array(items) => items.first()?,
        other => other,
    };
    let id = item.get("id").and_then(|v| v.as_i64())?;
    let owner = item.get("owner_id").and_then(|v| v.as_i64())?;
    if id <= 0 || owner == 0 {
        return None;
    }
    Some(format!("photo{owner}_{id}"))
}

/// 解析 status.get 响应 {"text": "..."}（兼容直接字符串）。
pub fn parse_status_text(resp: &Value) -> String {
    match resp {
        Value::String(s) => s.clone(),
        _ => resp.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string(),
    }
}

#[cfg(test)]
mod upload_status_tests {
    use super::*;
    use serde_json::json;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];

    #[test]
    fn upload_url_validation() {
        assert!(validate_upload_url("https://pu.vk.com/c123/upload.php?act=do_add").is_ok());
        assert!(validate_upload_url("https://vk.ru/upload").is_ok());
        assert!(validate_upload_url("http://127.0.0.1:18080/upload/photo").is_ok());
        assert!(validate_upload_url("https://evil.example.com/upload").is_err());
        assert!(validate_upload_url("http://pu.vk.com/upload").is_err());
        assert!(validate_upload_url("https://vk.com.evil.example.com/upload").is_err());
        assert!(validate_upload_url("not a url").is_err());
    }

    #[test]
    fn image_bytes_validation_and_safe_name() {
        let (ct, name) = validate_image_bytes("../../我的 照片!!.png", PNG).unwrap();
        assert_eq!(ct, "image/png");
        assert_eq!(name, "photo.png");
        let (ct, name) = validate_image_bytes("a b-1.jpeg", &[0xFF, 0xD8, 0xFF, 0]).unwrap();
        assert_eq!((ct, name.as_str()), ("image/jpeg", "ab-1.jpg"));
        assert!(validate_image_bytes("x.png", b"not an image").is_err());
        assert!(validate_image_bytes("x.png", &[]).is_err());
    }

    #[test]
    fn multipart_and_response_parsing() {
        let body = build_multipart_body("BOUND", "photo.png", "image/png", PNG);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"photo\"; filename=\"photo.png\""));
        assert!(text.contains("--BOUND--"));
        let (s, p, h) = parse_upload_response(&json!({"server": 123, "photo": "abc", "hash": "xyz"})).unwrap();
        assert_eq!((s, p.as_str(), h.as_str()), (123, "abc", "xyz"));
        assert!(parse_upload_response(&json!({"server": 1})).is_err());
        assert_eq!(
            parse_saved_photo_attachment(&json!([{"id": 457239999, "owner_id": 100000001}])).as_deref(),
            Some("photo100000001_457239999")
        );
        assert_eq!(parse_saved_photo_attachment(&json!([])), None);
        assert_eq!(parse_status_text(&json!({"text": "你好"})), "你好");
        assert_eq!(parse_status_text(&json!({})), "");
    }
}

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct VkUser {
    pub id: i64,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    #[serde(default)]
    pub screen_name: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub photo_200: Option<String>,
    #[serde(default)]
    pub online: Option<i64>,
    #[serde(default)]
    pub city: Option<Named>,
    #[serde(default)]
    pub followers_count: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Named {
    #[serde(default)]
    pub title: String,
}

impl VkUser {
    pub fn display_name(&self) -> String {
        format!("{} {}", self.first_name, self.last_name).trim().to_string()
    }
    pub fn summary_lines(&self) -> Vec<String> {
        let mut v = vec![
            format!("{}  (id: {})", self.display_name(), self.id),
        ];
        if let Some(s) = &self.screen_name {
            v.push(format!("短名：@{s}   主页：https://vk.ru/{s}"));
        }
        if let Some(s) = &self.status {
            if !s.is_empty() {
                v.push(format!("状态：{s}"));
            }
        }
        if let Some(c) = &self.city {
            if !c.title.is_empty() {
                v.push(format!("城市：{}", c.title));
            }
        }
        if let Some(n) = self.followers_count {
            v.push(format!("粉丝：{n}"));
        }
        v.push(format!("在线：{}", if self.online.unwrap_or(0) == 1 { "是" } else { "否/未知" }));
        v
    }
}

/// 从 API 返回的 response 值里提取 items 数组（friends/groups/conversations/newsfeed 通用）。
pub fn extract_items(resp: &Value) -> Vec<Value> {
    if let Some(items) = resp.get("items").and_then(|v| v.as_array()) {
        return items.clone();
    }
    if let Some(arr) = resp.as_array() {
        return arr.clone();
    }
    Vec::new()
}

pub fn item_count(resp: &Value) -> Option<i64> {
    resp.get("count").and_then(|v| v.as_i64())
}

pub fn format_user_item(v: &Value) -> String {
    let u: VkUser = serde_json::from_value(v.clone()).unwrap_or_default();
    if u.id != 0 {
        let online = if u.online.unwrap_or(0) == 1 { " [在线]" } else { "" };
        format!("{} (id: {}){}", u.display_name(), u.id, online)
    } else if let Some(id) = v.as_i64() {
        format!("用户 id: {id}")
    } else {
        truncate(&v.to_string(), 120)
    }
}

pub fn format_group_item(v: &Value) -> String {
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("(无名社群)");
    let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0);
    let screen = v.get("screen_name").and_then(|x| x.as_str()).unwrap_or("");
    let members = v.get("members_count").and_then(|x| x.as_i64());
    let mut s = format!("{name} (id: {id})");
    if !screen.is_empty() {
        s.push_str(&format!("  https://vk.ru/{screen}"));
    }
    if let Some(m) = members {
        s.push_str(&format!("  成员 {m}"));
    }
    s
}

pub fn format_conversation_item(v: &Value) -> String {
    let conv = v.get("conversation").unwrap_or(v);
    let peer = conv.get("peer");
    let peer_id = peer.and_then(|p| p.get("id")).and_then(|x| x.as_i64()).unwrap_or(0);
    let peer_type = peer.and_then(|p| p.get("type")).and_then(|x| x.as_str()).unwrap_or("?");
    let unread = conv.get("unread_count").and_then(|x| x.as_i64()).unwrap_or(0);
    let last_text = v
        .get("last_message")
        .and_then(|m| m.get("text"))
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let mut s = format!("会话 {peer_type} {peer_id}");
    if unread > 0 {
        s.push_str(&format!("  未读 {unread}"));
    }
    if !last_text.is_empty() {
        s.push_str(&format!("  最后：{}", truncate(last_text, 60)));
    }
    s
}

/// 会话条目的 peer_id（点开历史/发消息用）。
pub fn conversation_peer_id(v: &Value) -> Option<i64> {
    let conv = v.get("conversation").unwrap_or(v);
    conv.get("peer")
        .and_then(|p| p.get("id"))
        .and_then(|x| x.as_i64())
        .filter(|id| *id != 0)
}

/// 历史消息中文行：我发的标「我」，对方的解析 profiles 名字；纯附件如实标注。
pub fn format_history_item(v: &Value, profiles: &[Value]) -> String {
    let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
    let body = if !text.is_empty() {
        truncate(text, 500)
    } else if v.get("attachments").and_then(|a| a.as_array()).map(|a| !a.is_empty()).unwrap_or(false) {
        "[附件消息，本客户端暂不展开]".to_string()
    } else {
        "(空消息)".to_string()
    };
    if v.get("out").and_then(|x| x.as_i64()).unwrap_or(0) == 1 {
        format!("我：{body}")
    } else {
        let from = v.get("from_id").and_then(|x| x.as_i64()).unwrap_or(0);
        format!("{}：{body}", profile_name(profiles, &[], from))
    }
}

/// messages.send 响应：新消息 id（整数，个别格式为 {"message_id": N}）。
pub fn parse_sent_message_id(resp: &Value) -> Option<i64> {
    resp.as_i64().or_else(|| resp.get("message_id").and_then(|x| x.as_i64()))
}

pub fn format_news_item(v: &Value) -> String {
    let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
    let source = v.get("source_id").and_then(|x| x.as_i64()).unwrap_or(0);
    let date = v.get("date").and_then(|x| x.as_i64()).unwrap_or(0);
    let likes = v
        .get("likes")
        .and_then(|l| l.get("count"))
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    let body = if text.is_empty() { "(无文字，可能是图片/视频帖)".to_string() } else { truncate(text, 200) };
    format!("[来源 {source} · 时间戳 {date} · 赞 {likes}] {body}")
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    let clean: String = s.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    if clean.chars().count() <= max_chars {
        clean
    } else {
        let t: String = clean.chars().take(max_chars).collect();
        format!("{t}…")
    }
}


/// 从条目里提取可显示图片 URL：头像 photo_200/100，或帖子附件 photo 的合适尺寸。
pub fn extract_photo_url(v: &Value) -> Option<String> {
    for key in ["photo_200", "photo_100", "photo_50"] {
        if let Some(u) = v.get(key).and_then(|x| x.as_str()) {
            if !u.is_empty() {
                return Some(u.to_string());
            }
        }
    }
    let attachments = v.get("attachments")?.as_array()?;
    for att in attachments {
        if att.get("type").and_then(|t| t.as_str()) != Some("photo") {
            continue;
        }
        let sizes = att.get("photo").and_then(|p| p.get("sizes")).and_then(|x| x.as_array())?;
        // 选宽度 <=807 的最大一张，没有则选最大
        let mut best: Option<(i64, String)> = None;
        let mut largest: Option<(i64, String)> = None;
        for sz in sizes {
            let w = sz.get("width").and_then(|x| x.as_i64()).unwrap_or(0);
            if let Some(u) = sz.get("url").and_then(|x| x.as_str()) {
                if largest.as_ref().map(|(lw, _)| w > *lw).unwrap_or(true) {
                    largest = Some((w, u.to_string()));
                }
                if w <= 807 && best.as_ref().map(|(bw, _)| w > *bw).unwrap_or(true) {
                    best = Some((w, u.to_string()));
                }
            }
        }
        if let Some((_, u)) = best.or(largest) {
            return Some(u);
        }
    }
    None
}

/// 帖子引用 (owner_id, post_id)：动态流用 source_id+post_id，墙帖用 owner_id+id。
pub fn post_ref(v: &Value) -> Option<(i64, i64)> {
    let owner = v
        .get("source_id")
        .and_then(|x| x.as_i64())
        .or_else(|| v.get("owner_id").and_then(|x| x.as_i64()))?;
    let post = v
        .get("post_id")
        .and_then(|x| x.as_i64())
        .or_else(|| v.get("id").and_then(|x| x.as_i64()))?;
    if owner != 0 && post != 0 {
        Some((owner, post))
    } else {
        None
    }
}

pub fn format_comment_item(v: &Value, profiles: &[Value]) -> String {
    let from = v.get("from_id").and_then(|x| x.as_i64()).unwrap_or(0);
    let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
    let name = profiles
        .iter()
        .find(|p| p.get("id").and_then(|x| x.as_i64()) == Some(from))
        .map(|p| {
            format!(
                "{} {}",
                p.get("first_name").and_then(|x| x.as_str()).unwrap_or(""),
                p.get("last_name").and_then(|x| x.as_str()).unwrap_or("")
            )
            .trim()
            .to_string()
        })
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("用户 {from}"));
    format!("{name}：{}", truncate(text, 300))
}

/// 帖子点赞状态 (总数, 我是否已赞)：likes.count / likes.user_likes，缺失时 (0,false)。
pub fn like_state(v: &Value) -> (i64, bool) {
    let likes = v.get("likes");
    let count = likes.and_then(|l| l.get("count")).and_then(|x| x.as_i64()).unwrap_or(0);
    let liked = likes.and_then(|l| l.get("user_likes")).and_then(|x| x.as_i64()).unwrap_or(0) == 1;
    (count, liked)
}

/// likes.add/delete 响应 {"likes": N} -> N；isLiked 响应 {"liked":0/1}。
pub fn parse_likes_count(resp: &Value) -> Option<i64> {
    resp.get("likes").and_then(|x| x.as_i64())
}
pub fn parse_is_liked(resp: &Value) -> bool {
    resp.get("liked").and_then(|x| x.as_i64()).unwrap_or(0) == 1
}

fn profile_name(profiles: &[Value], groups: &[Value], id: i64) -> String {
    if id < 0 {
        if let Some(g) = groups.iter().find(|g| g.get("id").and_then(|x| x.as_i64()) == Some(-id)) {
            if let Some(n) = g.get("name").and_then(|x| x.as_str()) { return n.to_string(); }
        }
        return format!("社群 {}", -id);
    }
    profiles.iter().find(|p| p.get("id").and_then(|x| x.as_i64()) == Some(id))
        .map(|p| format!("{} {}", p.get("first_name").and_then(|x| x.as_str()).unwrap_or(""), p.get("last_name").and_then(|x| x.as_str()).unwrap_or("")).trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("用户 {id}"))
}

/// 通知条目中文行：类型映射 + 触发者 + 对象帖子/评论文本（未知类型如实显示原名）。
pub fn format_notification_item(v: &Value, profiles: &[Value], groups: &[Value]) -> String {
    let kind = v.get("type").and_then(|x| x.as_str()).unwrap_or("?");
    let kind_zh = match kind {
        "like_post" => "赞了帖子", "like_comment" => "赞了评论", "like_photo" => "赞了照片",
        "comment_post" => "评论了帖子", "comment_photo" => "评论了照片",
        "reply_comment" => "回复了评论", "follow" => "关注了你", "friend_accepted" => "接受了好友申请",
        "mention" => "提到了你", "repost" => "转发了帖子", other => other,
    };
    let fb_items = v.get("feedback").and_then(|f| f.get("items")).and_then(|x| x.as_array());
    let from = fb_items.and_then(|a| a.first()).and_then(|i| i.get("from_id")).and_then(|x| x.as_i64()).unwrap_or(0);
    let who = if from != 0 { profile_name(profiles, groups, from) } else { "有人".to_string() };
    let fb_count = v.get("feedback").and_then(|f| f.get("count")).and_then(|x| x.as_i64()).unwrap_or(1);
    let mut s = format!("{who} {kind_zh}");
    if fb_count > 1 { s.push_str(&format!("（共 {fb_count} 人）")); }
    if let Some(text) = v.get("parent").and_then(|p| p.get("text")).and_then(|x| x.as_str()).filter(|t| !t.is_empty()) {
        s.push_str(&format!("：「{}」", truncate(text, 60)));
    }
    if let Some(text) = fb_items.and_then(|a| a.first()).and_then(|i| i.get("text")).and_then(|x| x.as_str()).filter(|t| !t.is_empty()) {
        s.push_str(&format!(" — {}", truncate(text, 80)));
    }
    s
}


/// 视频时长中文格式：47 -> "0:47"，754 -> "12:34"，3725 -> "1:02:05"。
pub fn format_duration(secs: i64) -> String {
    let secs = secs.max(0);
    let (h, m, sec) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

/// 视频条目中文行：标题 + 时长/播放量/简介（缺字段如实省略，不编造）。
pub fn format_video_item(v: &Value) -> String {
    let title = v.get("title").and_then(|x| x.as_str()).filter(|t| !t.is_empty()).unwrap_or("(无标题视频)");
    let mut s = title.to_string();
    if let Some(d) = v.get("duration").and_then(|x| x.as_i64()) {
        s.push_str(&format!("  时长 {}", format_duration(d)));
    }
    if let Some(n) = v.get("views").and_then(|x| x.as_i64()) {
        s.push_str(&format!("  播放 {n}"));
    }
    if let Some(desc) = v.get("description").and_then(|x| x.as_str()).filter(|t| !t.is_empty()) {
        s.push_str(&format!("\n{}", truncate(desc, 160)));
    }
    s
}

/// 视频封面 URL：image 数组选宽度 <=800 的最大一张（无则最大），兼容 photo_800/320 旧字段。
pub fn video_cover_url(v: &Value) -> Option<String> {
    if let Some(arr) = v.get("image").and_then(|x| x.as_array()) {
        let mut best: Option<(i64, String)> = None;
        let mut largest: Option<(i64, String)> = None;
        for img in arr {
            let w = img.get("width").and_then(|x| x.as_i64()).unwrap_or(0);
            if let Some(u) = img.get("url").and_then(|x| x.as_str()).filter(|u| !u.is_empty()) {
                if largest.as_ref().map(|(lw, _)| w > *lw).unwrap_or(true) {
                    largest = Some((w, u.to_string()));
                }
                if w <= 800 && best.as_ref().map(|(bw, _)| w > *bw).unwrap_or(true) {
                    best = Some((w, u.to_string()));
                }
            }
        }
        if let Some((_, u)) = best.or(largest) {
            return Some(u);
        }
    }
    for key in ["photo_800", "photo_640", "photo_320"] {
        if let Some(u) = v.get(key).and_then(|x| x.as_str()).filter(|u| !u.is_empty()) {
            return Some(u.to_string());
        }
    }
    None
}

/// 官方视频页链接（浏览器打开播放）：由 owner_id+id 构造 vk.ru 地址，
/// 不信任响应里任意 player 域名，避免把用户带到第三方站点。
pub fn video_page_url(v: &Value) -> Option<String> {
    let owner = v.get("owner_id").and_then(|x| x.as_i64())?;
    let id = v.get("id").and_then(|x| x.as_i64())?;
    if owner != 0 && id != 0 {
        Some(format!("https://vk.ru/video{owner}_{id}"))
    } else {
        None
    }
}

/// 音乐条目中文行：艺人 — 歌名 + 时长/专辑（缺字段如实省略，不编造）。
pub fn format_audio_item(v: &Value) -> String {
    let artist = v.get("artist").and_then(|x| x.as_str()).filter(|t| !t.is_empty()).unwrap_or("(未知艺人)");
    let title = v.get("title").and_then(|x| x.as_str()).filter(|t| !t.is_empty()).unwrap_or("(无标题歌曲)");
    let mut s = format!("{artist} — {title}");
    if let Some(d) = v.get("duration").and_then(|x| x.as_i64()) {
        s.push_str(&format!("  时长 {}", format_duration(d)));
    }
    if let Some(album) = v.get("album").and_then(|a| a.get("title")).and_then(|x| x.as_str()).filter(|t| !t.is_empty()) {
        s.push_str(&format!("\n专辑：{}", truncate(album, 80)));
    }
    s
}

/// 音乐专辑封面 URL：album.thumb 的 photo_* 选较大可用一张，无则 None（界面占位）。
pub fn audio_cover_url(v: &Value) -> Option<String> {
    let thumb = v.get("album")?.get("thumb")?;
    for key in ["photo_600", "photo_300", "photo_270", "photo_135", "photo_68"] {
        if let Some(u) = thumb.get(key).and_then(|x| x.as_str()).filter(|u| !u.is_empty()) {
            return Some(u.to_string());
        }
    }
    None
}

/// 官方音乐页链接（浏览器打开播放）：由 owner_id+id 构造 vk.ru 地址，
/// 不信任响应里的 url 流媒体地址，避免下载/转存或被带到第三方站点。
pub fn audio_page_url(v: &Value) -> Option<String> {
    let owner = v.get("owner_id").and_then(|x| x.as_i64())?;
    let id = v.get("id").and_then(|x| x.as_i64())?;
    if owner != 0 && id != 0 {
        Some(format!("https://vk.ru/audio{owner}_{id}"))
    } else {
        None
    }
}


/// 相册条目中文行：标题 + 照片数/简介（缺字段如实省略）。
pub fn format_album_item(v: &Value) -> String {
    let title = v.get("title").and_then(|x| x.as_str()).filter(|t| !t.is_empty()).unwrap_or("(无标题相册)");
    let mut s = format!("相册：{title}");
    if let Some(n) = v.get("size").and_then(|x| x.as_i64()) {
        s.push_str(&format!("  共 {n} 张"));
    }
    if let Some(desc) = v.get("description").and_then(|x| x.as_str()).filter(|t| !t.is_empty()) {
        s.push_str(&format!("\n{}", truncate(desc, 120)));
    }
    s
}

/// 从 sizes 数组选宽度 <=807 的最大一张（无则最大），供相册封面/照片共用，避免拉原图。
fn pick_size_url(v: &Value) -> Option<String> {
    let arr = v.get("sizes")?.as_array()?;
    let mut best: Option<(i64, String)> = None;
    let mut largest: Option<(i64, String)> = None;
    for img in arr {
        let w = img.get("width").and_then(|x| x.as_i64()).unwrap_or(0);
        if let Some(u) = img.get("url").and_then(|x| x.as_str()).filter(|u| !u.is_empty()) {
            if largest.as_ref().map(|(lw, _)| w > *lw).unwrap_or(true) {
                largest = Some((w, u.to_string()));
            }
            if w <= 807 && best.as_ref().map(|(bw, _)| w > *bw).unwrap_or(true) {
                best = Some((w, u.to_string()));
            }
        }
    }
    best.or(largest).map(|(_, u)| u)
}

/// 相册封面 URL：sizes 优先，兼容 thumb_src；无则 None（界面占位）。
pub fn album_cover_url(v: &Value) -> Option<String> {
    pick_size_url(v).or_else(|| {
        v.get("thumb_src").and_then(|x| x.as_str()).filter(|u| !u.is_empty()).map(|u| u.to_string())
    })
}

/// 官方相册页链接：由 owner_id+id 构造（系统相册 id 为负数如 -6，同样合法）。
pub fn album_page_url(v: &Value) -> Option<String> {
    let owner = v.get("owner_id").and_then(|x| x.as_i64())?;
    let id = v.get("id").and_then(|x| x.as_i64())?;
    if owner != 0 && id != 0 {
        Some(format!("https://vk.ru/album{owner}_{id}"))
    } else {
        None
    }
}

/// 照片条目中文行：说明文字（无则占位）+ 点赞数。
pub fn format_photo_item(v: &Value) -> String {
    let text = v.get("text").and_then(|x| x.as_str()).filter(|t| !t.trim().is_empty());
    let mut s = match text {
        Some(t) => truncate(t, 160),
        None => "(无说明照片)".to_string(),
    };
    if let Some(n) = v.get("likes").and_then(|l| l.get("count")).and_then(|x| x.as_i64()) {
        s.push_str(&format!("  赞 {n}"));
    }
    s
}

/// 照片图片 URL：sizes 选 <=807 最大一张；兼容旧 photo_* 字段；无则 None。
pub fn photo_image_url(v: &Value) -> Option<String> {
    if let Some(u) = pick_size_url(v) {
        return Some(u);
    }
    for key in ["photo_807", "photo_604", "photo_130"] {
        if let Some(u) = v.get(key).and_then(|x| x.as_str()).filter(|u| !u.is_empty()) {
            return Some(u.to_string());
        }
    }
    None
}

/// 官方照片页链接：由 owner_id+id 构造，不信任响应里任意地址。
pub fn photo_page_url(v: &Value) -> Option<String> {
    let owner = v.get("owner_id").and_then(|x| x.as_i64())?;
    let id = v.get("id").and_then(|x| x.as_i64())?;
    if owner != 0 && id != 0 {
        Some(format!("https://vk.ru/photo{owner}_{id}"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_users_get_mock() {
        let resp = json!([{"id": 1, "first_name": "Pavel", "last_name": "Durov", "screen_name": "durov", "online": 0}]);
        let items = extract_items(&resp);
        assert_eq!(items.len(), 1);
        let u: VkUser = serde_json::from_value(items[0].clone()).unwrap();
        assert_eq!(u.display_name(), "Pavel Durov");
        assert!(u.summary_lines()[0].contains("id: 1"));
    }

    #[test]
    fn parse_friends_mock() {
        let resp = json!({"count": 2, "items": [
            {"id": 10, "first_name": "Anna", "last_name": "Ivanova", "online": 1},
            {"id": 11, "first_name": "Boris", "last_name": "Petrov", "online": 0}
        ]});
        assert_eq!(item_count(&resp), Some(2));
        let lines: Vec<String> = extract_items(&resp).iter().map(format_user_item).collect();
        assert!(lines[0].contains("Anna Ivanova"));
        assert!(lines[0].contains("在线"));
        assert!(!lines[1].contains("在线"));
    }

    #[test]
    fn parse_group_and_conversation_mock() {
        let g = json!({"id": 42, "name": "Rust RU", "screen_name": "rust_ru", "members_count": 1234});
        assert!(format_group_item(&g).contains("Rust RU"));
        let c = json!({"conversation": {"peer": {"id": 777, "type": "user"}, "unread_count": 3},
                       "last_message": {"text": "привет"}});
        let s = format_conversation_item(&c);
        assert!(s.contains("777") && s.contains("未读 3"));
    }

    #[test]
    fn photo_url_and_post_ref() {
        let item = crate::demo::newsfeed_get()["items"][0].clone();
        assert_eq!(extract_photo_url(&item).as_deref(), Some("demo://feed1"));
        assert_eq!(post_ref(&item), Some((-200000001, 501)));
        let user = json!({"id": 1, "photo_100": "https://x/y.jpg"});
        assert_eq!(extract_photo_url(&user).as_deref(), Some("https://x/y.jpg"));
        assert_eq!(post_ref(&json!({"id": 0})), None);
    }

    #[test]
    fn comment_format() {
        let resp = crate::demo::wall_get_comments(-1, 2);
        let profiles = resp["profiles"].as_array().unwrap().clone();
        let line = format_comment_item(&resp["items"][0], &profiles);
        assert!(line.contains("Анна"));
        assert!(line.contains("示例评论一"));
    }

    #[test]
    fn like_state_and_notification_format() {
        let feed = crate::demo::newsfeed_get();
        assert_eq!(like_state(&feed["items"][0]), (42, false));
        assert_eq!(like_state(&feed["items"][1]), (7, true));
        assert_eq!(parse_likes_count(&json!({"likes": 43})), Some(43));
        assert!(parse_is_liked(&json!({"liked": 1})));
        assert!(!parse_is_liked(&json!({"liked": 0})));
        let n = crate::demo::notifications_get();
        let profiles = n["profiles"].as_array().unwrap().clone();
        let line = format_notification_item(&n["items"][0], &profiles, &[]);
        assert!(line.contains("赞了帖子") && line.contains("共 3 人"), "{line}");
        let line2 = format_notification_item(&n["items"][2], &profiles, &[]);
        assert!(line2.contains("关注了你"), "{line2}");
        let unknown = format_notification_item(&json!({"type": "weird_new_type"}), &[], &[]);
        assert!(unknown.contains("weird_new_type"));
    }

    #[test]
    fn history_format_and_peer() {
        let convs = crate::demo::messages_get_conversations();
        assert_eq!(conversation_peer_id(&convs["items"][0]), Some(100000002));
        let hist = crate::demo::messages_get_history(100000002);
        let profiles = hist["profiles"].as_array().unwrap().clone();
        let items = extract_items(&hist);
        assert_eq!(items.len(), 3);
        assert!(format_history_item(&items[0], &profiles).contains("Анна"));
        assert!(format_history_item(&items[1], &profiles).starts_with("我："));
        assert_eq!(parse_sent_message_id(&json!(91001)), Some(91001));
        assert_eq!(parse_sent_message_id(&json!({"message_id": 7})), Some(7));
    }


    #[test]
    fn video_format_cover_and_link() {
        assert_eq!(format_duration(47), "0:47");
        assert_eq!(format_duration(754), "12:34");
        assert_eq!(format_duration(3725), "1:02:05");
        assert_eq!(format_duration(-5), "0:00");
        let resp = crate::demo::video_get();
        let items = extract_items(&resp);
        assert_eq!(items.len(), 3);
        let line = format_video_item(&items[0]);
        assert!(line.contains("示例视频一") && line.contains("12:34") && line.contains("播放 12345"), "{line}");
        assert_eq!(video_cover_url(&items[0]).as_deref(), Some("demo://video1"));
        assert_eq!(video_cover_url(&items[2]), None);
        assert_eq!(video_page_url(&items[1]).as_deref(), Some("https://vk.ru/video-200000001_456239002"));
        assert_eq!(video_page_url(&json!({"id": 0, "owner_id": 1})), None);
    }

    #[test]
    fn audio_format_cover_and_link() {
        let resp = crate::demo::audio_get();
        let items = extract_items(&resp);
        assert_eq!(items.len(), 3);
        let line = format_audio_item(&items[0]);
        assert!(line.contains("示例艺人 — 示例歌曲一") && line.contains("3:34") && line.contains("专辑：示例专辑"), "{line}");
        assert_eq!(audio_cover_url(&items[0]).as_deref(), Some("demo://audio1"));
        assert_eq!(audio_cover_url(&items[2]), None);
        assert_eq!(audio_page_url(&items[1]).as_deref(), Some("https://vk.ru/audio-200000001_456239102"));
        assert_eq!(audio_page_url(&json!({"id": 0, "owner_id": 1})), None);
        // 响应里即使带第三方 url 也不采用，只构造官方页
        let evil = json!({"id": 5, "owner_id": 6, "url": "https://evil.example/x.mp3"});
        assert_eq!(audio_page_url(&evil).as_deref(), Some("https://vk.ru/audio6_5"));
    }

    #[test]
    fn album_and_photo_format_cover_and_link() {
        let albums = crate::demo::photos_get_albums();
        let items = extract_items(&albums);
        assert!(format_album_item(&items[0]).contains("共 42 张"));
        assert_eq!(album_cover_url(&items[0]).as_deref(), Some("demo://album1"));
        assert_eq!(album_cover_url(&items[1]).as_deref(), Some("demo://album2"));
        assert_eq!(album_cover_url(&items[2]), None);
        assert_eq!(album_page_url(&items[1]).as_deref(), Some("https://vk.ru/album100000001_-6"));
        assert_eq!(album_page_url(&json!({"id": 0, "owner_id": 1})), None);
        let photos = crate::demo::photos_get_all();
        let pitems = extract_items(&photos);
        assert!(format_photo_item(&pitems[0]).contains("赞 12"));
        assert!(format_photo_item(&pitems[1]).contains("(无说明照片)"));
        // 选 <=807 最大一张，不拉 2560 原图
        assert_eq!(photo_image_url(&pitems[0]).as_deref(), Some("demo://photo1"));
        assert_eq!(photo_image_url(&pitems[2]), None);
        assert_eq!(photo_page_url(&pitems[1]).as_deref(), Some("https://vk.ru/photo-200000001_457239002"));
    }

    #[test]
    fn truncate_works() {
        assert_eq!(truncate("hello", 10), "hello");
        assert!(truncate(&"a".repeat(50), 10).ends_with('…'));
    }
}

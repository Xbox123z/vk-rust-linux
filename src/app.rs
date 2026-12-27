use eframe::egui;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;
use vk_rust_linux::api::ApiClient;
use vk_rust_linux::auth;
use vk_rust_linux::config::{Config, StoredToken};
use vk_rust_linux::{demo, images, models, token_store};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Profile,
    Feed,
    Friends,
    Groups,
    Messages,
    Notifications,
    Videos,
    Music,
    Photos,
    Search,
    Post,
    Settings,
}

impl Tab {
    fn title(&self) -> &'static str {
        match self {
            Tab::Profile => "我的主页",
            Tab::Feed => "动态流",
            Tab::Friends => "好友",
            Tab::Groups => "社群",
            Tab::Messages => "消息",
            Tab::Notifications => "通知",
            Tab::Videos => "视频",
            Tab::Music => "音乐",
            Tab::Photos => "相册",
            Tab::Search => "搜索用户",
            Tab::Post => "发帖",
            Tab::Settings => "登录 / 设置",
        }
    }
}

#[derive(Clone)]
struct Entry {
    text: String,
    image_url: Option<String>,
    post: Option<(i64, i64)>,
    likes_count: Option<i64>,
    liked: bool,
    peer: Option<i64>,
    link: Option<String>,
    link_label: Option<String>,
}

impl Entry {
    fn text_only(s: String) -> Self {
        Self { text: s, image_url: None, post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None }
    }
}

enum Msg {
    Entries(Tab, Vec<Entry>),
    Status(String),
    TokenReady,
    Image(String, Result<(usize, usize, Vec<u8>), String>),
    Comments((i64, i64), Vec<String>),
    LongPollLine(String),
    LongPollStopped(String),
    LikeUpdated((i64, i64), bool, Option<i64>),
    History(i64, Vec<String>),
    ProfileStatus(String),
    MessageSent(i64, String, Option<i64>),
}

enum TexState {
    Loading,
    Ready(egui::TextureHandle),
    Failed(String),
}

pub struct VkApp {
    tab: Tab,
    status: String,
    entries: Vec<Entry>,
    config: Config,
    client_id_input: String,
    secret_input: String,
    token_input: String,
    search_query: String,
    post_text: String,
    post_confirm: bool,
    post_image_path: String,
    profile_status: String,
    profile_status_input: String,
    status_confirm: bool,
    busy: bool,
    demo_mode: bool,
    textures: HashMap<String, TexState>,
    // 评论
    selected_post: Option<(i64, i64)>,
    comments: Vec<String>,
    comment_text: String,
    comment_confirm: bool,
    // 消息历史/发送
    selected_peer: Option<i64>,
    history: Vec<String>,
    message_text: String,
    message_confirm: bool,
    // 长轮询
    long_poll_on: bool,
    long_poll_stop: Option<Arc<AtomicBool>>,
    long_poll_lines: Vec<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl VkApp {
    pub fn new() -> Self {
        let demo_mode = std::env::var("VK_DEMO").map(|v| v == "1").unwrap_or(false);
        let config = Config::load();
        let (tx, rx) = channel();
        let has_token = StoredToken::load().map(|t| !t.is_expired()).unwrap_or(false);
        let mut app = Self {
            tab: if demo_mode { Tab::Feed } else if has_token { Tab::Profile } else { Tab::Settings },
            status: if demo_mode {
                "演示模式：本地示例数据，未登录任何真实账号；图片/评论/各列表均可点开看。".into()
            } else if has_token {
                "本机已有登录令牌，可直接使用各功能；令牌失效时请到「登录 / 设置」重新登录。".into()
            } else {
                "尚未登录：请到「登录 / 设置」用官方页面登录/注册，或粘贴已有 access token。也可以先开演示模式看看界面。".into()
            },
            entries: vec![Entry::text_only("点左侧功能，再点「刷新」加载数据。".into())],
            client_id_input: config.client_id.clone(),
            secret_input: String::new(),
            token_input: String::new(),
            search_query: String::new(),
            post_text: String::new(),
            post_confirm: false,
            post_image_path: String::new(),
            profile_status: if demo_mode { vk_rust_linux::api::parse_status_text(&demo::status_get()) } else { String::new() },
            profile_status_input: if demo_mode { vk_rust_linux::api::parse_status_text(&demo::status_get()) } else { String::new() },
            status_confirm: false,
            busy: false,
            demo_mode,
            textures: HashMap::new(),
            selected_post: None,
            comments: Vec::new(),
            comment_text: String::new(),
            comment_confirm: false,
            selected_peer: None,
            history: Vec::new(),
            message_text: String::new(),
            message_confirm: false,
            long_poll_on: false,
            long_poll_stop: None,
            long_poll_lines: Vec::new(),
            config,
            tx,
            rx,
        };
        if demo_mode {
            app.entries = demo_entries(Tab::Feed);
            app.selected_post = Some((-200000001, 501));
            app.comments = demo_comment_lines(-200000001, 501);
        }
        app
    }

    fn client(&self) -> Option<ApiClient> {
        StoredToken::load()
            .filter(|t| !t.is_expired())
            .map(|t| ApiClient::with_base_url(t.access_token, &self.config.api_base_url))
    }

    fn spawn_entries<F>(&mut self, tab: Tab, job: F)
    where
        F: FnOnce(ApiClient) -> Vec<Entry> + Send + 'static,
    {
        if self.demo_mode {
            self.entries = demo_entries(tab);
            self.status = format!("演示模式：{}示例数据已加载。", tab.title());
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录或令牌已过期：请先到「登录 / 设置」登录，或打开演示模式。".into();
            self.tab = Tab::Settings;
            return;
        };
        self.busy = true;
        self.status = format!("正在加载{}…（已按 2.5 请求/秒限速）", tab.title());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let entries = job(client);
            let _ = tx.send(Msg::Entries(tab, entries));
        });
    }

    fn refresh_current(&mut self) {
        match self.tab {
            Tab::Profile => self.spawn_entries(Tab::Profile, |c| match c.users_get_me() {
                Ok(resp) => entries_from_profile(&resp),
                Err(e) => vec![Entry::text_only(e.user_message_zh())],
            }),
            Tab::Feed => self.spawn_entries(Tab::Feed, |c| match c.newsfeed_get(30) {
                Ok(resp) => {
                    let items = models::extract_items(&resp);
                    if items.is_empty() {
                        vec![Entry::text_only("动态流为空，或当前权限下没有可显示的动态。".into())]
                    } else {
                        items.iter().map(entry_from_news).collect()
                    }
                }
                Err(e) => vec![
                    Entry::text_only(e.user_message_zh()),
                    Entry::text_only("说明：动态流接口对第三方应用权限较严，权限不足时这里会如实报错，不会绕过。".into()),
                ],
            }),
            Tab::Friends => self.spawn_entries(Tab::Friends, |c| match c.friends_get(100) {
                Ok(resp) => {
                    let mut out = vec![Entry::text_only(format!("好友总数：{}", models::item_count(&resp).unwrap_or(0)))];
                    out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                        text: models::format_user_item(v),
                        image_url: models::extract_photo_url(v),
                        post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
                    }));
                    out
                }
                Err(e) => vec![Entry::text_only(e.user_message_zh())],
            }),
            Tab::Groups => self.spawn_entries(Tab::Groups, |c| match c.groups_get(100) {
                Ok(resp) => {
                    let mut out = vec![Entry::text_only(format!("社群总数：{}", models::item_count(&resp).unwrap_or(0)))];
                    out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                        text: models::format_group_item(v),
                        image_url: models::extract_photo_url(v),
                        post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
                    }));
                    out
                }
                Err(e) => vec![Entry::text_only(e.user_message_zh())],
            }),
            Tab::Messages => self.spawn_entries(Tab::Messages, |c| match c.messages_get_conversations(50) {
                Ok(resp) => {
                    let mut out = vec![Entry::text_only(format!("会话总数：{}", models::item_count(&resp).unwrap_or(0)))];
                    out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                        text: models::format_conversation_item(v),
                        image_url: None, post: None, likes_count: None, liked: false,
                        peer: models::conversation_peer_id(v), link: None, link_label: None,
                    }));
                    out
                }
                Err(e) => vec![
                    Entry::text_only(e.user_message_zh()),
                    Entry::text_only("说明：消息接口对第三方应用权限受限是平台政策，权限不足时请用 VK 官方网站/App 看消息。".into()),
                ],
            }),
            Tab::Notifications => self.spawn_entries(Tab::Notifications, |c| match c.notifications_get(50) {
                Ok(resp) => notification_entries(&resp),
                Err(e) => vec![
                    Entry::text_only(e.user_message_zh()),
                    Entry::text_only("说明：通知接口对第三方应用权限不足时如实降级，不会绕过。".into()),
                ],
            }),
            Tab::Videos => self.spawn_entries(Tab::Videos, |c| match c.video_get(50) {
                Ok(resp) => video_entries(&resp),
                Err(e) => vec![
                    Entry::text_only(e.user_message_zh()),
                    Entry::text_only("说明：视频接口对第三方应用权限不足时如实降级；播放走 VK 官方页面，本客户端不下载/转存视频。".into()),
                ],
            }),
            Tab::Music => self.spawn_entries(Tab::Music, |c| match c.audio_get(100) {
                Ok(resp) => audio_entries(&resp),
                Err(e) => vec![
                    Entry::text_only(e.user_message_zh()),
                    Entry::text_only("说明：音乐接口对第三方应用权限限制很严，权限不足时如实降级；播放走 VK 官方页面，本客户端不下载/转存音频。".into()),
                ],
            }),
            Tab::Photos => self.spawn_entries(Tab::Photos, |c| {
                // 相册与照片各拉一次（限速器统一节流）；任一失败如实降级，另一半照常显示
                let mut out = Vec::new();
                match c.photos_get_albums() {
                    Ok(resp) => out.extend(album_entries(&resp)),
                    Err(e) => {
                        out.push(Entry::text_only(e.user_message_zh()));
                        out.push(Entry::text_only("说明：相册接口权限不足时如实降级，不会绕过。".into()));
                    }
                }
                match c.photos_get_all(50) {
                    Ok(resp) => out.extend(photo_entries(&resp)),
                    Err(e) => out.push(Entry::text_only(format!("照片列表：{}", e.user_message_zh()))),
                }
                out
            }),
            _ => {}
        }
    }

    fn toggle_like(&mut self, owner_id: i64, post_id: i64, currently_liked: bool) {
        if self.demo_mode {
            for e in self.entries.iter_mut().filter(|e| e.post == Some((owner_id, post_id))) {
                e.liked = !currently_liked;
                if let Some(n) = e.likes_count {
                    e.likes_count = Some(if currently_liked { (n - 1).max(0) } else { n + 1 });
                }
            }
            self.status = if currently_liked { "演示模式：已取消点赞（仅本机）。".into() } else { "演示模式：已点赞（仅本机，未发送）。".into() };
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法点赞。".into();
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = if currently_liked {
                client.likes_delete_post(owner_id, post_id)
            } else {
                client.likes_add_post(owner_id, post_id)
            };
            match result {
                Ok(resp) => {
                    let _ = tx.send(Msg::LikeUpdated((owner_id, post_id), !currently_liked, models::parse_likes_count(&resp)));
                }
                Err(e) => {
                    let _ = tx.send(Msg::Status(e.user_message_zh()));
                }
            }
        });
    }

    fn load_comments(&mut self, owner_id: i64, post_id: i64) {
        self.selected_post = Some((owner_id, post_id));
        if self.demo_mode {
            self.comments = demo_comment_lines(owner_id, post_id);
            self.status = "演示模式：示例评论已加载。".into();
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法加载评论。".into();
            return;
        };
        self.busy = true;
        self.comments = vec!["正在加载评论…".into()];
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let lines = match client.wall_get_comments(owner_id, post_id, 50) {
                Ok(resp) => comment_lines_from_resp(&resp),
                Err(e) => vec![
                    e.user_message_zh(),
                    "说明：评论接口权限不足时如实降级，不会绕过。".into(),
                ],
            };
            let _ = tx.send(Msg::Comments((owner_id, post_id), lines));
        });
    }

    fn send_comment(&mut self) {
        let Some((owner_id, post_id)) = self.selected_post else { return };
        let text = self.comment_text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.comment_confirm = false;
        if self.demo_mode {
            self.comments.push(format!("我（演示）：{text}"));
            self.comment_text.clear();
            self.status = "演示模式：评论只显示在本机，未发送到任何服务器。".into();
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法发评论。".into();
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let msg = match client.wall_create_comment(owner_id, post_id, &text) {
                Ok(resp) => format!("评论已发布，comment_id：{}", resp.get("comment_id").cloned().unwrap_or_default()),
                Err(e) => e.user_message_zh(),
            };
            let _ = tx.send(Msg::Status(msg));
        });
        self.comment_text.clear();
    }

    fn load_history(&mut self, peer_id: i64) {
        self.selected_peer = Some(peer_id);
        if self.demo_mode {
            self.history = history_lines_from_resp(&demo::messages_get_history(peer_id));
            self.status = "演示模式：示例会话历史已加载。".into();
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法加载会话历史。".into();
            return;
        };
        self.busy = true;
        self.history = vec!["正在加载会话历史…".into()];
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let lines = match client.messages_get_history(peer_id, 50) {
                Ok(resp) => history_lines_from_resp(&resp),
                Err(e) => vec![
                    e.user_message_zh(),
                    "说明：消息接口对第三方应用权限受限是平台政策，权限不足时如实降级，不会绕过。".into(),
                ],
            };
            let _ = tx.send(Msg::History(peer_id, lines));
        });
    }

    fn send_message(&mut self) {
        let Some(peer_id) = self.selected_peer else { return };
        let text = self.message_text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.message_confirm = false;
        if self.demo_mode {
            self.history.push(format!("我（演示）：{text}"));
            self.message_text.clear();
            self.status = "演示模式：消息只显示在本机，未发送到任何服务器。".into();
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法发送消息。".into();
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            match client.messages_send(peer_id, &text) {
                Ok(resp) => {
                    let _ = tx.send(Msg::MessageSent(peer_id, text, models::parse_sent_message_id(&resp)));
                }
                Err(e) => {
                    let _ = tx.send(Msg::Status(e.user_message_zh()));
                }
            }
        });
        self.message_text.clear();
    }

    fn load_status(&mut self) {
        if self.demo_mode {
            self.profile_status = vk_rust_linux::api::parse_status_text(&demo::status_get());
            self.profile_status_input = self.profile_status.clone();
            return;
        }
        let Some(client) = self.client() else { return };
        let tx = self.tx.clone();
        std::thread::spawn(move || match client.status_get() {
            Ok(resp) => { let _ = tx.send(Msg::ProfileStatus(vk_rust_linux::api::parse_status_text(&resp))); }
            Err(e) => { let _ = tx.send(Msg::Status(format!("读取状态失败：{}", e.user_message_zh()))); }
        });
    }

    fn save_status(&mut self) {
        let text = self.profile_status_input.trim().to_string();
        self.status_confirm = false;
        if self.demo_mode {
            self.profile_status = text;
            self.status = "演示模式：状态只显示在本机，未发送到任何服务器。".into();
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法设置状态。".into();
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || match client.status_set(&text) {
            Ok(_) => { let _ = tx.send(Msg::ProfileStatus(text)); }
            Err(e) => { let _ = tx.send(Msg::Status(e.user_message_zh())); }
        });
    }

    fn toggle_long_poll(&mut self, on: bool) {
        if !on {
            if let Some(stop) = &self.long_poll_stop {
                stop.store(true, Ordering::Relaxed);
            }
            self.long_poll_on = false;
            self.status = "长轮询已关闭。".into();
            return;
        }
        if self.demo_mode {
            self.long_poll_on = true;
            self.long_poll_lines = vec!["演示模式：长轮询示例事件（本地生成，未联网）".into(),
                "[新消息 · 对方 100000002] 示例长轮询新消息".into()];
            self.status = "演示模式长轮询示例已显示。".into();
            return;
        }
        let Some(client) = self.client() else {
            self.status = "尚未登录，无法开启长轮询。".into();
            self.long_poll_on = false;
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.long_poll_stop = Some(stop.clone());
        self.long_poll_on = true;
        self.status = "长轮询开启中（可选功能；消息权限受限时会如实报错并自动关闭，不硬闯）…".into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let server_info = match client.messages_get_long_poll_server() {
                Ok(v) => v,
                Err(e) => {
                    let _ = tx.send(Msg::LongPollStopped(format!(
                        "长轮询不可用：{}。这是平台对第三方消息权限的限制，已自动关闭。",
                        e.user_message_zh()
                    )));
                    return;
                }
            };
            let server = server_info.get("server").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let key = server_info.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let mut ts = server_info.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
            while !stop.load(Ordering::Relaxed) {
                match client.long_poll_check(&server, &key, ts) {
                    Ok(body) => {
                        if let Some(failed) = body.get("failed").and_then(|v| v.as_i64()) {
                            let _ = tx.send(Msg::LongPollStopped(format!(
                                "长轮询被服务器要求重连（failed={failed}），已停手关闭；需要时重新打开开关。"
                            )));
                            return;
                        }
                        let (new_ts, lines) = vk_rust_linux::api::format_long_poll_updates(&body);
                        if let Some(t) = new_ts {
                            ts = t;
                        }
                        for line in lines {
                            let _ = tx.send(Msg::LongPollLine(line));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Msg::LongPollStopped(format!("长轮询出错已关闭：{}", e.user_message_zh())));
                        return;
                    }
                }
            }
        });
    }

    fn start_oauth_login(&mut self) {
        self.config.client_id = self.client_id_input.trim().to_string();
        if !self.secret_input.trim().is_empty() {
            self.config.client_secret = self.secret_input.trim().to_string();
        }
        let _ = self.config.save();
        let client_id = match self.config.parse_client_id() {
            Ok(v) => v,
            Err(e) => {
                self.status = e.user_message_zh();
                return;
            }
        };
        let state = auth::random_state();
        let url = auth::build_authorize_url(client_id, &self.config.redirect_uri, &self.config.scopes, &state);
        if let Err(e) = auth::open_in_system_browser(&url) {
            self.status = format!("{}。授权链接：{url}", e.user_message_zh());
            return;
        }
        self.busy = true;
        self.status = "已在系统浏览器打开 VK 官方登录页：请在官方页面完成登录/验证，完成后会自动跳回本客户端（5 分钟内）。".into();
        let tx = self.tx.clone();
        let cfg = self.config.clone();
        std::thread::spawn(move || {
            let port = url_port(&cfg.redirect_uri).unwrap_or(8765);
            let token_url = if cfg.api_base_url.contains("127.0.0.1") || cfg.api_base_url.contains("localhost") {
                format!("{}/access_token", cfg.api_base_url.trim_end_matches('/'))
            } else {
                auth::TOKEN_URL.to_string()
            };
            let result = auth::wait_for_callback(port, &state, Duration::from_secs(300))
                .and_then(|code| auth::exchange_code_for_token_at(&token_url, client_id, &cfg.client_secret, &cfg.redirect_uri, &code))
                .and_then(|tok| tok.save().map(|_| tok));
            match result {
                Ok(_) => {
                    let _ = tx.send(Msg::Status("登录成功，令牌已只存本机（keyring 优先/0600 文件回退）。正在加载主页…".into()));
                    let _ = tx.send(Msg::TokenReady);
                }
                Err(e) => {
                    let _ = tx.send(Msg::Status(e.user_message_zh()));
                }
            }
        });
    }

    fn save_pasted_token(&mut self) {
        let tok = self.token_input.trim().to_string();
        if tok.len() < 20 {
            self.status = "粘贴的令牌太短，请确认复制完整（不要把令牌发给任何人）。".into();
            return;
        }
        let stored = StoredToken { access_token: tok, user_id: None, expires_at_unix: None };
        match stored.save() {
            Ok(backend) => {
                self.token_input.clear();
                self.status = format!("令牌已只存本机（{}）。点「我的主页」刷新验证。", backend.describe_zh());
                self.tab = Tab::Profile;
                self.refresh_current();
            }
            Err(e) => self.status = e.user_message_zh(),
        }
    }

    fn ensure_image(&mut self, url: &str) {
        if self.textures.contains_key(url) {
            return;
        }
        self.textures.insert(url.to_string(), TexState::Loading);
        let tx = self.tx.clone();
        let url_owned = url.to_string();
        std::thread::spawn(move || {
            let result = images::load_image_rgba(&url_owned);
            let _ = tx.send(Msg::Image(url_owned, result));
        });
    }

    fn image_ui(&mut self, ui: &mut egui::Ui, url: &str, max_w: f32) {
        self.ensure_image(url);
        match self.textures.get(url) {
            Some(TexState::Ready(tex)) => {
                let size = tex.size_vec2();
                let scale = (max_w / size.x).min(1.0);
                ui.image((tex.id(), size * scale));
            }
            Some(TexState::Failed(reason)) => {
                ui.label(format!("[图片加载失败，占位] {reason}"));
            }
            _ => {
                ui.label("[图片加载中…]");
            }
        }
    }
}

fn url_port(u: &str) -> Option<u16> {
    url::Url::parse(u).ok().and_then(|p| p.port())
}

fn entries_from_profile(resp: &serde_json::Value) -> Vec<Entry> {
    let items = models::extract_items(resp);
    if let Some(first) = items.first() {
        let u: models::VkUser = serde_json::from_value(first.clone()).unwrap_or_default();
        let mut out = vec![Entry {
            text: u.summary_lines().join("\n"),
            image_url: models::extract_photo_url(first),
            post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
        }];
        out.extend(u.summary_lines().into_iter().skip(1).map(Entry::text_only));
        out
    } else {
        vec![Entry::text_only("没有返回用户信息。".into())]
    }
}

fn entry_from_news(v: &serde_json::Value) -> Entry {
    let (likes, liked) = models::like_state(v);
    Entry {
        text: models::format_news_item(v),
        image_url: models::extract_photo_url(v),
        post: models::post_ref(v),
        likes_count: Some(likes),
        liked,
        peer: None, link: None, link_label: None,
    }
}

fn notification_entries(resp: &serde_json::Value) -> Vec<Entry> {
    let profiles = resp.get("profiles").and_then(|p| p.as_array()).cloned().unwrap_or_default();
    let groups = resp.get("groups").and_then(|g| g.as_array()).cloned().unwrap_or_default();
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec![Entry::text_only("暂无通知。".into())];
    }
    let mut out = vec![Entry::text_only(format!("通知总数：{}", models::item_count(resp).unwrap_or(items.len() as i64)))];
    out.extend(items.iter().map(|v| Entry::text_only(models::format_notification_item(v, &profiles, &groups))));
    out
}

fn video_entries(resp: &serde_json::Value) -> Vec<Entry> {
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec![Entry::text_only("暂无视频。".into())];
    }
    let mut out = vec![Entry::text_only(format!("视频总数：{}", models::item_count(resp).unwrap_or(items.len() as i64)))];
    out.extend(items.iter().map(|v| Entry {
        text: models::format_video_item(v),
        image_url: models::video_cover_url(v),
        post: None, likes_count: None, liked: false, peer: None,
        link: models::video_page_url(v),
        link_label: Some("在浏览器打开视频（VK 官方页面播放）".into()),
    }));
    out
}

fn audio_entries(resp: &serde_json::Value) -> Vec<Entry> {
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec![Entry::text_only("暂无音乐。".into())];
    }
    let mut out = vec![Entry::text_only(format!("音乐总数：{}", models::item_count(resp).unwrap_or(items.len() as i64)))];
    out.extend(items.iter().map(|v| Entry {
        text: models::format_audio_item(v),
        image_url: models::audio_cover_url(v),
        post: None, likes_count: None, liked: false, peer: None,
        link: models::audio_page_url(v),
        link_label: Some("在浏览器打开音乐（VK 官方页面播放）".into()),
    }));
    out
}

fn album_entries(resp: &serde_json::Value) -> Vec<Entry> {
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec![Entry::text_only("暂无相册。".into())];
    }
    let mut out = vec![Entry::text_only(format!("相册总数：{}", models::item_count(resp).unwrap_or(items.len() as i64)))];
    out.extend(items.iter().map(|v| Entry {
        text: models::format_album_item(v),
        image_url: models::album_cover_url(v),
        post: None, likes_count: None, liked: false, peer: None,
        link: models::album_page_url(v),
        link_label: Some("在浏览器打开相册（VK 官方页面）".into()),
    }));
    out
}

fn photo_entries(resp: &serde_json::Value) -> Vec<Entry> {
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec![Entry::text_only("暂无照片。".into())];
    }
    let mut out = vec![Entry::text_only(format!("照片总数：{}（显示最近一批）", models::item_count(resp).unwrap_or(items.len() as i64)))];
    out.extend(items.iter().map(|v| Entry {
        text: models::format_photo_item(v),
        image_url: models::photo_image_url(v),
        post: None, likes_count: None, liked: false, peer: None,
        link: models::photo_page_url(v),
        link_label: Some("在浏览器打开照片（VK 官方页面）".into()),
    }));
    out
}

fn comment_lines_from_resp(resp: &serde_json::Value) -> Vec<String> {
    let profiles = resp.get("profiles").and_then(|p| p.as_array()).cloned().unwrap_or_default();
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec!["暂无评论。".into()];
    }
    let mut out = vec![format!("评论总数：{}", models::item_count(resp).unwrap_or(items.len() as i64))];
    out.extend(items.iter().map(|v| models::format_comment_item(v, &profiles)));
    out
}

fn history_lines_from_resp(resp: &serde_json::Value) -> Vec<String> {
    let profiles = resp.get("profiles").and_then(|p| p.as_array()).cloned().unwrap_or_default();
    let items = models::extract_items(resp);
    if items.is_empty() {
        return vec!["暂无历史消息。".into()];
    }
    let mut out = vec![format!("历史消息总数：{}", models::item_count(resp).unwrap_or(items.len() as i64))];
    out.extend(items.iter().map(|v| models::format_history_item(v, &profiles)));
    out
}

fn demo_comment_lines(owner_id: i64, post_id: i64) -> Vec<String> {
    comment_lines_from_resp(&demo::wall_get_comments(owner_id, post_id))
}

fn demo_entries(tab: Tab) -> Vec<Entry> {
    match tab {
        Tab::Profile => entries_from_profile(&demo::users_get_me()),
        Tab::Feed => models::extract_items(&demo::newsfeed_get()).iter().map(entry_from_news).collect(),
        Tab::Friends => {
            let resp = demo::friends_get();
            let mut out = vec![Entry::text_only(format!("好友总数：{}（演示）", models::item_count(&resp).unwrap_or(0)))];
            out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                text: models::format_user_item(v),
                image_url: models::extract_photo_url(v),
                post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
            }));
            out
        }
        Tab::Groups => {
            let resp = demo::groups_get();
            let mut out = vec![Entry::text_only(format!("社群总数：{}（演示）", models::item_count(&resp).unwrap_or(0)))];
            out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                text: models::format_group_item(v),
                image_url: models::extract_photo_url(v),
                post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
            }));
            out
        }
        Tab::Messages => {
            let resp = demo::messages_get_conversations();
            let mut out = vec![Entry::text_only(format!("会话总数：{}（演示）", models::item_count(&resp).unwrap_or(0)))];
            out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                text: models::format_conversation_item(v),
                image_url: None, post: None, likes_count: None, liked: false,
                peer: models::conversation_peer_id(v), link: None, link_label: None,
            }));
            out
        }
        Tab::Notifications => notification_entries(&demo::notifications_get()),
        Tab::Videos => video_entries(&demo::video_get()),
        Tab::Music => audio_entries(&demo::audio_get()),
        Tab::Photos => {
            let mut out = album_entries(&demo::photos_get_albums());
            out.extend(photo_entries(&demo::photos_get_all()));
            out
        }
        Tab::Search => {
            let resp = demo::users_search("示例");
            models::extract_items(&resp).iter().map(|v| Entry {
                text: models::format_user_item(v),
                image_url: models::extract_photo_url(v),
                post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
            }).collect()
        }
        _ => vec![Entry::text_only("演示模式示例数据。".into())],
    }
}

impl eframe::App for VkApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Entries(tab, entries) => {
                    self.busy = false;
                    if tab == self.tab {
                        self.entries = entries;
                    }
                    self.status = format!("{}已更新。", tab.title());
                }
                Msg::Status(s) => {
                    self.busy = false;
                    self.status = s;
                }
                Msg::TokenReady => {
                    self.busy = false;
                    self.tab = Tab::Profile;
                    self.refresh_current();
                }
                Msg::Image(url, result) => match result {
                    Ok((w, h, rgba)) => {
                        let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                        let tex = ctx.load_texture(format!("img:{url}"), image, egui::TextureOptions::LINEAR);
                        self.textures.insert(url, TexState::Ready(tex));
                    }
                    Err(reason) => {
                        self.textures.insert(url, TexState::Failed(reason));
                    }
                },
                Msg::Comments(post, lines) => {
                    self.busy = false;
                    if self.selected_post == Some(post) {
                        self.comments = lines;
                    }
                    self.status = "评论已更新。".into();
                }
                Msg::LongPollLine(line) => {
                    self.long_poll_lines.push(line);
                    if self.long_poll_lines.len() > 100 {
                        self.long_poll_lines.drain(0..50);
                    }
                }
                Msg::LikeUpdated(post, liked, count) => {
                    self.busy = false;
                    for e in self.entries.iter_mut().filter(|e| e.post == Some(post)) {
                        e.liked = liked;
                        if count.is_some() {
                            e.likes_count = count;
                        }
                    }
                    self.status = if liked { "已点赞。".into() } else { "已取消点赞。".into() };
                }
                Msg::History(peer, lines) => {
                    self.busy = false;
                    if self.selected_peer == Some(peer) {
                        self.history = lines;
                    }
                    self.status = "会话历史已更新。".into();
                }
                Msg::MessageSent(peer, text, id) => {
                    self.busy = false;
                    if self.selected_peer == Some(peer) {
                        self.history.push(format!("我：{text}"));
                    }
                    self.status = match id {
                        Some(id) => format!("消息已发送，message_id：{id}"),
                        None => "消息已发送。".into(),
                    };
                }
                Msg::ProfileStatus(text) => {
                    self.busy = false;
                    self.profile_status = text.clone();
                    self.profile_status_input = text;
                    self.status = "个人状态已更新。".into();
                }
                Msg::LongPollStopped(s) => {
                    self.long_poll_on = false;
                    self.status = s;
                }
            }
        }
        if self.busy || self.textures.values().any(|t| matches!(t, TexState::Loading)) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("VK Rust Linux");
                ui.label(if self.demo_mode {
                    "演示模式（本地示例数据，未登录）"
                } else {
                    "官方 OAuth + api.vk.ru · 限速 2.5 请求/秒"
                });
                if self.busy {
                    ui.spinner();
                }
            });
            ui.label(&self.status);
        });

        egui::SidePanel::left("nav").resizable(false).show(ctx, |ui| {
            for tab in [Tab::Profile, Tab::Feed, Tab::Friends, Tab::Groups, Tab::Messages, Tab::Notifications, Tab::Videos, Tab::Music, Tab::Photos, Tab::Search, Tab::Post, Tab::Settings] {
                if ui.selectable_label(self.tab == tab, tab.title()).clicked() {
                    self.tab = tab;
                    if self.demo_mode && !matches!(tab, Tab::Settings | Tab::Post) {
                        self.entries = demo_entries(tab);
                    }
                }
            }
            ui.separator();
            let mut demo_on = self.demo_mode;
            if ui.checkbox(&mut demo_on, "演示模式").changed() {
                self.demo_mode = demo_on;
                if demo_on {
                    self.status = "演示模式已打开：本地示例数据，未登录任何真实账号。".into();
                    if !matches!(self.tab, Tab::Settings | Tab::Post) {
                        self.entries = demo_entries(self.tab);
                    }
                } else {
                    self.status = "演示模式已关闭：回到真实登录状态（官方 OAuth）。".into();
                }
            }
            if ui.button("在浏览器打开 vk.ru").clicked() {
                let _ = auth::open_in_system_browser(auth::LOGIN_HOME_URL);
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Settings => self.settings_ui(ui),
            Tab::Search => {
                ui.heading("搜索用户");
                ui.horizontal(|ui| {
                    ui.label("关键词：");
                    ui.text_edit_singleline(&mut self.search_query);
                    if ui.button("搜索").clicked() {
                        if self.demo_mode {
                            self.entries = demo_entries(Tab::Search);
                        } else {
                            let q = self.search_query.clone();
                            self.spawn_entries(Tab::Search, move |c| match c.users_search(&q, 30) {
                                Ok(resp) => {
                                    let mut out = vec![Entry::text_only(format!("找到约 {} 人", models::item_count(&resp).unwrap_or(0)))];
                                    out.extend(models::extract_items(&resp).iter().map(|v| Entry {
                                        text: models::format_user_item(v),
                                        image_url: models::extract_photo_url(v),
                                        post: None, likes_count: None, liked: false, peer: None, link: None, link_label: None,
                                    }));
                                    out
                                }
                                Err(e) => vec![Entry::text_only(e.user_message_zh())],
                            });
                        }
                    }
                });
                self.entries_ui(ui);
            }
            Tab::Post => {
                ui.heading("发帖到我的墙");
                ui.label("内容：");
                ui.text_edit_multiline(&mut self.post_text);
                ui.checkbox(&mut self.post_confirm, "我确认要公开发布这条帖子");
                let enabled = self.post_confirm && !self.post_text.trim().is_empty() && !self.busy;
                if ui.add_enabled(enabled, egui::Button::new("发布")).clicked() {
                    let text = self.post_text.clone();
                    self.post_confirm = false;
                    if self.demo_mode {
                        self.entries = vec![Entry::text_only(format!("演示模式：帖子只显示在本机，未发送。内容：{text}"))];
                        self.status = "演示模式发帖完成（本地）。".into();
                    } else {
                        self.spawn_entries(Tab::Post, move |c| match c.wall_post(&text) {
                            Ok(resp) => vec![Entry::text_only(format!("发布成功，帖子 id：{}", resp.get("post_id").cloned().unwrap_or_default()))],
                            Err(e) => vec![Entry::text_only(e.user_message_zh())],
                        });
                    }
                }
                ui.separator();
                ui.label("带图片发帖：填本机图片路径（JPG/PNG/GIF，≤50MB），上面的帖子内容作为文字说明（可空）。");
                ui.horizontal(|ui| {
                    ui.label("图片路径：");
                    ui.text_edit_singleline(&mut self.post_image_path);
                });
                let img_enabled = self.post_confirm && !self.post_image_path.trim().is_empty() && !self.busy;
                if ui.add_enabled(img_enabled, egui::Button::new("上传图片并发帖")).clicked() {
                    let text = self.post_text.clone();
                    let path = self.post_image_path.trim().to_string();
                    self.post_confirm = false;
                    if self.demo_mode {
                        self.entries = vec![Entry::text_only(format!("演示模式：图片只在本机示意，未上传。路径：{path}；说明：{text}"))];
                        self.status = "演示模式带图发帖完成（本地）。".into();
                    } else {
                        self.spawn_entries(Tab::Post, move |c| {
                            let bytes = match std::fs::read(&path) {
                                Ok(b) => b,
                                Err(e) => return vec![Entry::text_only(format!("读不到图片文件（{path}）：{e}。请检查路径。"))],
                            };
                            let name = std::path::Path::new(&path)
                                .file_name().map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "photo".into());
                            match c.upload_wall_photo(&name, &bytes, &text)
                                .and_then(|att| c.wall_post_with_attachments(&text, Some(&att))) {
                                Ok(resp) => vec![Entry::text_only(format!("带图发布成功，帖子 id：{}", resp.get("post_id").cloned().unwrap_or_default()))],
                                Err(e) => vec![Entry::text_only(e.user_message_zh())],
                            }
                        });
                    }
                }
                self.entries_ui(ui);
            }
            Tab::Profile => {
                ui.heading("我的主页");
                if ui.button("刷新").clicked() {
                    self.refresh_current();
                    self.load_status();
                }
                self.entries_ui(ui);
                ui.separator();
                ui.heading("我的状态");
                ui.label(if self.profile_status.is_empty() {
                    "当前状态：（未加载或为空，点「刷新」读取；留空保存可清空状态）".to_string()
                } else {
                    format!("当前状态：{}", self.profile_status)
                });
                ui.horizontal(|ui| {
                    ui.label("新状态（最多 140 字）：");
                    ui.text_edit_singleline(&mut self.profile_status_input);
                });
                ui.checkbox(&mut self.status_confirm, "我确认要把这个状态公开显示在我的主页");
                let enabled = self.status_confirm && !self.busy;
                if ui.add_enabled(enabled, egui::Button::new("保存状态")).clicked() {
                    self.save_status();
                }
            }
            Tab::Messages => {
                ui.heading("消息");
                if ui.button("刷新会话").clicked() {
                    self.refresh_current();
                }
                let mut lp = self.long_poll_on;
                if ui.checkbox(&mut lp, "实时推送（Long Poll，可选；权限受限自动降级关闭）").changed() {
                    self.toggle_long_poll(lp);
                }
                self.entries_ui(ui);
                self.history_ui(ui);
                if !self.long_poll_lines.is_empty() {
                    ui.separator();
                    ui.heading("实时事件");
                    for line in &self.long_poll_lines {
                        ui.label(line);
                    }
                }
            }
            Tab::Feed => {
                ui.heading("动态流");
                if ui.button("刷新").clicked() {
                    self.refresh_current();
                }
                self.entries_ui(ui);
                self.comments_ui(ui);
            }
            tab => {
                ui.heading(tab.title());
                if ui.button("刷新").clicked() {
                    self.refresh_current();
                }
                self.entries_ui(ui);
            }
        });
    }
}

impl VkApp {
    fn entries_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        let entries = self.entries.clone();
        let mut clicked_post: Option<(i64, i64)> = None;
        let mut clicked_like: Option<(i64, i64, bool)> = None;
        let mut clicked_peer: Option<i64> = None;
        let mut clicked_link: Option<String> = None;
        egui::ScrollArea::vertical().max_height(ui.available_height() * 0.48).show(ui, |ui| {
            for entry in &entries {
                if let Some(url) = &entry.image_url {
                    let url = url.clone();
                    self.image_ui(ui, &url, 420.0);
                }
                ui.label(&entry.text);
                if let Some(post) = entry.post {
                    ui.horizontal(|ui| {
                        if ui.button("查看评论").clicked() {
                            clicked_post = Some(post);
                        }
                        let label = match (entry.liked, entry.likes_count) {
                            (true, Some(n)) => format!("取消点赞（{n}）"),
                            (false, Some(n)) => format!("点赞（{n}）"),
                            (true, None) => "取消点赞".to_string(),
                            (false, None) => "点赞".to_string(),
                        };
                        if ui.add_enabled(!self.busy, egui::Button::new(label)).clicked() {
                            clicked_like = Some((post.0, post.1, entry.liked));
                        }
                    });
                }
                if let Some(link) = &entry.link {
                    let label = entry.link_label.as_deref().unwrap_or("在浏览器打开（VK 官方页面）");
                    if ui.button(label).clicked() {
                        clicked_link = Some(link.clone());
                    }
                }
                if let Some(peer) = entry.peer {
                    if ui.button("查看历史 / 发消息").clicked() {
                        clicked_peer = Some(peer);
                    }
                }
                ui.separator();
            }
        });
        if let Some(link) = clicked_link {
            if self.demo_mode {
                self.status = format!("演示模式：真实模式下会在浏览器打开官方页面 {link}（示例数据，未打开）。");
            } else {
                match auth::open_in_system_browser(&link) {
                    Ok(()) => self.status = "已在系统浏览器打开 VK 官方页面。".into(),
                    Err(e) => self.status = format!("{}。官方页面：{link}", e.user_message_zh()),
                }
            }
        }
        if let Some(peer) = clicked_peer {
            self.load_history(peer);
        }
        if let Some((owner, post)) = clicked_post {
            self.load_comments(owner, post);
        }
        if let Some((owner, post, liked)) = clicked_like {
            self.toggle_like(owner, post, liked);
        }
    }

    fn history_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        match self.selected_peer {
            Some(peer) => ui.heading(format!("会话历史（对方 {peer}）")),
            None => ui.heading("会话历史（点会话下「查看历史 / 发消息」）"),
        };
        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
            if self.history.is_empty() {
                ui.label("暂无历史数据。");
            }
            for line in &self.history {
                ui.label(line);
                ui.separator();
            }
        });
        ui.horizontal(|ui| {
            ui.label("写消息：");
            ui.text_edit_singleline(&mut self.message_text);
        });
        ui.checkbox(&mut self.message_confirm, "我确认要把这条消息发给对方");
        let enabled = self.message_confirm && !self.message_text.trim().is_empty() && self.selected_peer.is_some() && !self.busy;
        if ui.add_enabled(enabled, egui::Button::new("发送消息")).clicked() {
            self.send_message();
        }
        ui.label("说明：消息接口对第三方应用权限受限，发送失败时会如实显示中文原因并停手，不会重试硬闯。");
    }

    fn comments_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        match self.selected_post {
            Some((owner, post)) => ui.heading(format!("评论（帖子 {owner}_{post}）")),
            None => ui.heading("评论（点帖子下「查看评论」）"),
        };
        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
            if self.comments.is_empty() {
                ui.label("暂无评论数据。");
            }
            for line in &self.comments {
                ui.label(line);
                ui.separator();
            }
        });
        ui.horizontal(|ui| {
            ui.label("写评论：");
            ui.text_edit_singleline(&mut self.comment_text);
        });
        ui.checkbox(&mut self.comment_confirm, "我确认要公开发布这条评论");
        let enabled = self.comment_confirm && !self.comment_text.trim().is_empty() && self.selected_post.is_some() && !self.busy;
        if ui.add_enabled(enabled, egui::Button::new("发布评论")).clicked() {
            self.send_comment();
        }
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("登录 / 注册（官方页面）");
            ui.label(format!("客户端版本：v{}（官方 OAuth + api.vk.ru，限速 2.5 请求/秒）", env!("CARGO_PKG_VERSION")));
            ui.label("注册和登录都在 VK 官方页面完成（含手机号验证、验证码、解冻），本客户端不收集账号密码、不绕过任何验证。谁的账号谁本人登录。");
            ui.horizontal(|ui| {
                if ui.button("打开 VK 官方注册页").clicked() {
                    match auth::open_in_system_browser(auth::REGISTER_URL) {
                        Ok(()) => self.status = "已打开官方注册页：注册完成后回到这里点「官方登录授权」。".into(),
                        Err(e) => self.status = e.user_message_zh(),
                    }
                }
                if ui.button("打开 vk.ru 首页").clicked() {
                    let _ = auth::open_in_system_browser(auth::LOGIN_HOME_URL);
                }
            });
            ui.separator();
            ui.heading("演示模式（不用登录先看界面）");
            ui.label("左侧勾选「演示模式」即可用本地示例数据看主页/动态/好友/社群/消息/通知/视频/搜索/评论/图片，不联网、不涉及任何真实账号。");
            ui.separator();
            ui.heading("方式一：OAuth 授权（推荐）");
            ui.label("需要你自己在 dev.vk.com 建一个应用，拿到数字 client_id（和 client_secret）。步骤见 README。");
            ui.horizontal(|ui| {
                ui.label("client_id：");
                ui.text_edit_singleline(&mut self.client_id_input);
            });
            ui.horizontal(|ui| {
                ui.label("client_secret（只存本机，可空）：");
                ui.add(egui::TextEdit::singleline(&mut self.secret_input).password(true));
            });
            ui.label(format!("回调地址（建应用时填这个）：{}", self.config.redirect_uri));
            ui.label(format!("权限 scope：{}", self.config.scopes));
            ui.label(format!("API 地址：{}（默认官方；本地 mock 自测时才改）", self.config.api_base_url));
            if ui.button("官方登录授权（打开系统浏览器）").clicked() {
                self.start_oauth_login();
            }
            ui.separator();
            ui.heading("方式二：粘贴已有 access token（兜底）");
            ui.label("没有 client_id 时可用。不要把令牌发给任何人、不要贴到聊天里。");
            ui.label(token_store::storage_description_zh());
            ui.add(egui::TextEdit::singleline(&mut self.token_input).password(true).hint_text("粘贴 access token"));
            if ui.button("保存令牌并验证").clicked() {
                self.save_pasted_token();
            }
            ui.separator();
            if ui.button("退出登录（删除本机令牌）").clicked() {
                StoredToken::clear();
                self.status = "已删除本机令牌（keyring 与文件均已清除）。".into();
            }
            ui.label("封控说明：本客户端走官方接口并限速，能降低风险，但平台仍可能因异地登录、频繁操作等触发验证/解冻；遇到时只能按官方页面提示本人完成，本客户端会停手并如实提示。");
        });
    }
}

//! 全链路集成测试：本地 mock 服务 + 模拟 OAuth 回调 + 令牌落盘/恢复/清除
//! + 主页→动态→好友→社群→消息→搜索→发帖→评论→长轮询→风控错误停手。
//! 不连外网、不涉及任何真实账号。

use std::io::{Read, Write};
use std::time::Duration;
use vk_rust_linux::api::ApiClient;
use vk_rust_linux::config::StoredToken;
use vk_rust_linux::{auth, mock, models, token_store};

#[test]
fn full_mock_chain() {
    let server = mock::MockServer::start(0).unwrap();
    let base = server.base_url.clone();
    assert!(base.starts_with("http://127.0.0.1:"));

    // 1) 模拟 OAuth 回调：本地监听收到 code/state（state 不匹配应拒绝，另测）
    let state = "test-state-42";
    let listener_port = {
        // 先占一个空闲端口号再释放给 wait_for_callback 用
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let state_owned = state.to_string();
    let waiter = std::thread::spawn(move || {
        auth::wait_for_callback(listener_port, &state_owned, Duration::from_secs(10))
    });
    std::thread::sleep(Duration::from_millis(300));
    {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", listener_port)).unwrap();
        let req = format!(
            "GET /callback?code=mock-code&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = stream.read_to_string(&mut resp);
        assert!(resp.contains("授权已收到"));
    }
    let code = waiter.join().unwrap().unwrap();
    assert_eq!(code, "mock-code");

    // 2) code 换令牌走 mock
    let token_url = format!("{base}/access_token");
    let tok = auth::exchange_code_for_token_at(
        &token_url,
        1234567,
        "mock-secret-for-local-test",
        "http://127.0.0.1:8765/callback",
        &code,
    )
    .unwrap();
    assert_eq!(tok.user_id, Some(100000001));
    assert!(!tok.is_expired());

    // 3) 令牌落盘（强制文件回退隔离测试）→ 0600 → 重新加载恢复登录态 → 清除
    let dir = std::env::temp_dir().join(format!("vk-mock-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let backend = token_store::save_token(&dir, &tok, false).unwrap();
    assert_eq!(backend, token_store::StorageBackend::FileFallback);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(token_store::token_file_in(&dir)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let restored: StoredToken = token_store::load_token(&dir, false).unwrap();
    assert_eq!(restored.user_id, Some(100000001));

    // 4) 用恢复的令牌连 mock API 跑全功能链
    let client = ApiClient::with_base_url(restored.access_token.clone(), &base);
    assert!(client.is_mock());

    let me = client.users_get_me().unwrap();
    let items = models::extract_items(&me);
    let u: models::VkUser = serde_json::from_value(items[0].clone()).unwrap();
    assert_eq!(u.id, 100000001);
    assert_eq!(models::extract_photo_url(&items[0]).as_deref(), Some("demo://avatar"));

    let feed = client.newsfeed_get(30).unwrap();
    let feed_items = models::extract_items(&feed);
    assert_eq!(feed_items.len(), 3);
    assert_eq!(models::extract_photo_url(&feed_items[0]).as_deref(), Some("demo://feed1"));
    let (owner, post) = models::post_ref(&feed_items[0]).unwrap();

    let friends = client.friends_get(100).unwrap();
    assert_eq!(models::item_count(&friends), Some(3));

    let groups = client.groups_get(100).unwrap();
    assert_eq!(models::item_count(&groups), Some(2));

    let convs = client.messages_get_conversations(50).unwrap();
    assert_eq!(models::item_count(&convs), Some(2));

    // 4a) 会话历史 + 发送消息（mock）
    let conv_items = models::extract_items(&convs);
    let peer = models::conversation_peer_id(&conv_items[0]).unwrap();
    assert_eq!(peer, 100000002);
    let hist = client.messages_get_history(peer, 50).unwrap();
    let hist_items = models::extract_items(&hist);
    assert_eq!(hist_items.len(), 3);
    let hist_profiles = hist["profiles"].as_array().unwrap().clone();
    assert!(models::format_history_item(&hist_items[1], &hist_profiles).starts_with("我："));
    let sent = client.messages_send(peer, "mock 发送消息测试").unwrap();
    assert_eq!(models::parse_sent_message_id(&sent), Some(91001));
    assert!(client.messages_send(peer, "   ").is_err());
    assert!(client.messages_send(0, "hi").is_err());
    assert!(client.messages_get_history(0, 10).is_err());

    let found = client.users_search("示例", 30).unwrap();
    assert_eq!(models::extract_items(&found).len(), 1);

    let posted = client.wall_post("mock 发帖测试").unwrap();
    assert_eq!(posted["post_id"], 999);

    let comments = client.wall_get_comments(owner, post, 50).unwrap();
    assert_eq!(models::extract_items(&comments).len(), 2);

    let created = client.wall_create_comment(owner, post, "mock 评论测试").unwrap();
    assert_eq!(created["comment_id"], 8001);

    // 4b) 点赞/取消/是否已赞 + 通知
    assert_eq!(models::like_state(&feed_items[0]), (42, false));
    assert!(!models::parse_is_liked(&client.likes_is_liked_post(owner, post).unwrap()));
    assert_eq!(models::parse_likes_count(&client.likes_add_post(owner, post).unwrap()), Some(43));
    assert_eq!(models::parse_likes_count(&client.likes_delete_post(owner, post).unwrap()), Some(42));
    let notifs = client.notifications_get(50).unwrap();
    assert_eq!(models::item_count(&notifs), Some(3));
    let profiles = notifs["profiles"].as_array().unwrap().clone();
    let nline = models::format_notification_item(&models::extract_items(&notifs)[0], &profiles, &[]);
    assert!(nline.contains("赞了帖子"), "{nline}");

    // 4c) 视频列表（只读+封面+官方页链接）
    let videos = client.video_get(50).unwrap();
    assert_eq!(models::item_count(&videos), Some(3));
    let video_items = models::extract_items(&videos);
    assert!(models::format_video_item(&video_items[0]).contains("12:34"));
    assert_eq!(models::video_cover_url(&video_items[0]).as_deref(), Some("demo://video1"));
    assert_eq!(models::video_page_url(&video_items[0]).as_deref(), Some("https://vk.ru/video100000001_456239001"));

    // 4d) 音乐列表（只读+封面+官方页链接，不用流媒体 url）
    let audios = client.audio_get(100).unwrap();
    assert_eq!(models::item_count(&audios), Some(3));
    let audio_items = models::extract_items(&audios);
    assert!(models::format_audio_item(&audio_items[0]).contains("3:34"));
    assert_eq!(models::audio_cover_url(&audio_items[0]).as_deref(), Some("demo://audio1"));
    assert_eq!(models::audio_cover_url(&audio_items[2]), None);
    assert_eq!(models::audio_page_url(&audio_items[0]).as_deref(), Some("https://vk.ru/audio100000001_456239101"));

    let albums = client.photos_get_albums().expect("photos.getAlbums");
    assert_eq!(models::item_count(&albums), Some(3));
    let album_items = models::extract_items(&albums);
    assert!(models::format_album_item(&album_items[0]).contains("共 42 张"));
    assert_eq!(models::album_cover_url(&album_items[0]).as_deref(), Some("demo://album1"));
    assert_eq!(models::album_page_url(&album_items[1]).as_deref(), Some("https://vk.ru/album100000001_-6"));
    let photos = client.photos_get_all(50).expect("photos.getAll");
    assert_eq!(models::item_count(&photos), Some(3));
    let photo_items = models::extract_items(&photos);
    assert_eq!(models::photo_image_url(&photo_items[0]).as_deref(), Some("demo://photo1"));
    assert_eq!(models::photo_image_url(&photo_items[2]), None);
    assert_eq!(models::photo_page_url(&photo_items[0]).as_deref(), Some("https://vk.ru/photo100000001_457239001"));

    // 4e) 个人状态 status.get/set（超长本地拒绝、不发请求）
    let st = client.status_get().unwrap();
    assert!(vk_rust_linux::api::parse_status_text(&st).contains("演示"));
    assert_eq!(client.status_set("mock 新状态").unwrap(), serde_json::json!(1));
    assert!(client.status_set(&"长".repeat(141)).is_err());

    // 4f) 图片上传全链路：getWallUploadServer → multipart 上传 → saveWallPhoto → 带图发帖
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
    let att = client.upload_wall_photo("测试图.png", png, "mock 图片说明").unwrap();
    assert_eq!(att, "photo100000001_457239999");
    let posted_img = client.wall_post_with_attachments("mock 带图发帖", Some(&att)).unwrap();
    assert_eq!(posted_img["post_id"], 999);
    // 纯图片无文字也可发；两者皆空本地拒绝；非图片字节本地拒绝
    assert_eq!(client.wall_post_with_attachments("", Some(&att)).unwrap()["post_id"], 999);
    assert!(client.wall_post_with_attachments("", None).is_err());
    assert!(client.upload_wall_photo("x.png", b"not an image", "").is_err());

    // 5) 长轮询：拿 server → a_check 一次
    let lp = client.messages_get_long_poll_server().unwrap();
    let lp_server = lp["server"].as_str().unwrap().to_string();
    let lp_key = lp["key"].as_str().unwrap().to_string();
    let lp_ts = lp["ts"].as_i64().unwrap();
    let updates = client.long_poll_check(&lp_server, &lp_key, lp_ts).unwrap();
    let (new_ts, lines) = vk_rust_linux::api::format_long_poll_updates(&updates);
    assert_eq!(new_ts, Some(lp_ts + 1));
    assert_eq!(lines.len(), 1);

    // 6) 风控错误停手：6/9/14/17/29 全部 must_stop 且中文提示
    for code in [6, 9, 14, 17, 29] {
        let err = client
            .call("newsfeed.get", &[("mock_error", code.to_string())])
            .unwrap_err();
        assert!(err.must_stop(), "error {code} must stop");
        assert!(err.user_message_zh().contains(&code.to_string()));
    }
    // 非风控错误不误判停手
    let err = client.call("newsfeed.get", &[("mock_error", "7".into())]).unwrap_err();
    assert!(!err.must_stop());

    // 7) 坏令牌被 mock 拒绝（error 5）
    let bad = ApiClient::with_base_url("bad".into(), &base);
    let err = bad.users_get_me().unwrap_err();
    assert!(err.user_message_zh().contains("重新登录"));

    // 8) 退出登录清除
    token_store::clear_token(&dir, false);
    assert!(token_store::load_token(&dir, false).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn callback_state_mismatch_rejected() {
    let port = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let waiter = std::thread::spawn(move || {
        auth::wait_for_callback(port, "expected-state", Duration::from_secs(10))
    });
    std::thread::sleep(Duration::from_millis(300));
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(b"GET /callback?code=mock-code&state=wrong HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let result = waiter.join().unwrap();
    assert!(result.is_err());
    assert!(result.unwrap_err().user_message_zh().contains("state"));
}

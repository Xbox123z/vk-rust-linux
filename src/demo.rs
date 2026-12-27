//! 内置示例数据（演示模式 + 本地 mock 服务共用）。
//! 格式按 api.vk.ru 真实响应结构构造；全部为虚构示例，不含任何真实账号数据。

use serde_json::{json, Value};

pub fn users_get_me() -> Value {
    json!([{
        "id": 100000001,
        "first_name": "示例",
        "last_name": "用户",
        "screen_name": "demo_user",
        "status": "演示模式：这是本地示例数据，未登录任何真实账号",
        "photo_200": "demo://avatar",
        "online": 1,
        "city": {"id": 1, "title": "Москва（示例）"},
        "followers_count": 128
    }])
}

pub fn newsfeed_get() -> Value {
    json!({
        "count": 3,
        "items": [
            {
                "type": "post", "source_id": -200000001, "post_id": 501, "date": 1766580000,
                "text": "示例动态一：Rust Linux 客户端演示帖子，带图片附件。",
                "likes": {"count": 42, "user_likes": 0}, "comments": {"count": 2},
                "attachments": [{"type": "photo", "photo": {"id": 9001, "owner_id": -200000001,
                    "sizes": [
                        {"type": "m", "url": "demo://feed1-small", "width": 130, "height": 87},
                        {"type": "x", "url": "demo://feed1", "width": 604, "height": 340}
                    ]}}]
            },
            {
                "type": "post", "source_id": 100000002, "post_id": 502, "date": 1766576400,
                "text": "示例动态二：纯文字帖子，可以点「查看评论」看示例评论，也可以发评论（演示模式只本地显示）。",
                "likes": {"count": 7, "user_likes": 1}, "comments": {"count": 1}, "attachments": []
            },
            {
                "type": "post", "source_id": -200000002, "post_id": 503, "date": 1766572800,
                "text": "示例动态三：第二张图片附件，验证图片缓存与占位降级。",
                "likes": {"count": 99, "user_likes": 0}, "comments": {"count": 0},
                "attachments": [{"type": "photo", "photo": {"id": 9002, "owner_id": -200000002,
                    "sizes": [{"type": "x", "url": "demo://feed3", "width": 604, "height": 340}]}}]
            }
        ],
        "profiles": [],
        "groups": []
    })
}

pub fn friends_get() -> Value {
    json!({"count": 3, "items": [
        {"id": 100000002, "first_name": "Анна", "last_name": "Примерова", "online": 1, "photo_100": "demo://friend1"},
        {"id": 100000003, "first_name": "Борис", "last_name": "Тестов", "online": 0, "photo_100": "demo://friend2"},
        {"id": 100000004, "first_name": "示例", "last_name": "好友", "online": 1, "photo_100": "demo://friend3"}
    ]})
}

pub fn groups_get() -> Value {
    json!({"count": 2, "items": [
        {"id": 200000001, "name": "Rust 社区（示例）", "screen_name": "rust_demo", "members_count": 12345, "photo_100": "demo://group1"},
        {"id": 200000002, "name": "Linux 桌面（示例）", "screen_name": "linux_demo", "members_count": 6789, "photo_100": "demo://group2"}
    ]})
}

pub fn messages_get_conversations() -> Value {
    json!({"count": 2, "items": [
        {"conversation": {"peer": {"id": 100000002, "type": "user"}, "unread_count": 2},
         "last_message": {"id": 1, "date": 1766580000, "text": "Привет! 这是示例消息。"}},
        {"conversation": {"peer": {"id": 2000000001i64, "type": "chat"}, "unread_count": 0},
         "last_message": {"id": 2, "date": 1766576400, "text": "示例群聊最后一条消息"}}
    ]})
}

pub fn messages_get_history(peer_id: i64) -> Value {
    json!({"count": 3, "items": [
        {"id": 101, "date": 1766579000, "from_id": peer_id, "peer_id": peer_id, "out": 0,
         "text": "Привет! 这是示例历史消息一。"},
        {"id": 102, "date": 1766579500, "from_id": 100000001, "peer_id": peer_id, "out": 1,
         "text": "示例回复：这是我发的示例消息。"},
        {"id": 103, "date": 1766580000, "from_id": peer_id, "peer_id": peer_id, "out": 0,
         "text": "演示模式下发消息只显示在本机，不会真的发出去。"}
    ], "profiles": [
        {"id": 100000002, "first_name": "Анна", "last_name": "Примерова"}
    ], "groups": []})
}

pub fn users_search(query: &str) -> Value {
    json!({"count": 1, "items": [
        {"id": 100000005, "first_name": "搜索", "last_name": format!("结果（关键词：{query}）"), "online": 0, "photo_100": "demo://search1"}
    ]})
}

pub fn wall_get_comments(owner_id: i64, post_id: i64) -> Value {
    json!({"count": 2, "items": [
        {"id": 7001, "from_id": 100000002, "date": 1766580100,
         "text": format!("示例评论一（帖子 {owner_id}_{post_id}）：演示模式本地数据。")},
        {"id": 7002, "from_id": 100000003, "date": 1766580200,
         "text": "示例评论二：真实模式下这里是 wall.getComments 的返回。"}
    ], "profiles": [
        {"id": 100000002, "first_name": "Анна", "last_name": "Примерова"},
        {"id": 100000003, "first_name": "Борис", "last_name": "Тестов"}
    ]})
}

pub fn long_poll_server(base: &str) -> Value {
    json!({"key": "mock-long-poll-key", "server": format!("{base}/longpoll"), "ts": 1000})
}

pub fn long_poll_updates(ts: i64) -> Value {
    json!({"ts": ts + 1, "updates": [[4, 9001, 1, 100000002, 1766580300, "示例长轮询新消息", {"title": ""}]]})
}

pub fn notifications_get() -> Value {
    json!({
        "last_viewed": 1766580000,
        "count": 3,
        "items": [
            {"type": "like_post", "date": 1766581000,
             "parent": {"id": 501, "owner_id": -200000001, "text": "示例动态一"},
             "feedback": {"count": 3, "items": [{"from_id": 100000002}]}},
            {"type": "comment_post", "date": 1766582000,
             "parent": {"id": 502, "owner_id": 100000002, "text": "示例动态二"},
             "feedback": {"count": 1, "items": [{"from_id": 100000003, "text": "示例评论通知"}]}},
            {"type": "follow", "date": 1766583000,
             "feedback": {"count": 1, "items": [{"from_id": 100000004}]}}
        ],
        "profiles": [
            {"id": 100000002, "first_name": "Анна", "last_name": "Примерова"},
            {"id": 100000003, "first_name": "Борис", "last_name": "Тестов"},
            {"id": 100000004, "first_name": "示例", "last_name": "好友"}
        ],
        "groups": []
    })
}

pub fn audio_get() -> Value {
    json!({"count": 3, "items": [
        {"id": 456239101, "owner_id": 100000001, "artist": "示例艺人", "title": "示例歌曲一",
         "duration": 214, "date": 1766580000,
         "album": {"id": 1, "title": "示例专辑", "thumb": {"photo_300": "demo://audio1", "photo_135": "demo://audio1-small"}}},
        {"id": 456239102, "owner_id": -200000001, "artist": "社群乐队", "title": "示例歌曲二（短）",
         "duration": 47, "date": 1766576400,
         "album": {"id": 2, "title": "社群专辑", "thumb": {"photo_135": "demo://audio2"}}},
        {"id": 456239103, "owner_id": 100000001, "artist": "无封面艺人", "title": "示例歌曲三：无封面降级",
         "duration": 3725, "date": 1766572800}
    ]})
}

pub fn photos_get_albums() -> Value {
    json!({"count": 3, "items": [
        {"id": 300001, "owner_id": 100000001, "title": "示例相册一：旅行", "description": "演示相册，不联网。",
         "size": 42, "created": 1766580000, "updated": 1766583600,
         "sizes": [{"type": "m", "url": "demo://album1-small", "width": 130, "height": 87},
                   {"type": "x", "url": "demo://album1", "width": 604, "height": 403}]},
        {"id": -6, "owner_id": 100000001, "title": "墙上照片", "size": 7,
         "thumb_src": "demo://album2"},
        {"id": 300003, "owner_id": 100000001, "title": "示例相册三：无封面降级", "size": 0}
    ]})
}

pub fn photos_get_all() -> Value {
    json!({"count": 3, "items": [
        {"id": 457239001, "owner_id": 100000001, "album_id": 300001, "text": "示例照片一：湖边",
         "date": 1766580000, "likes": {"count": 12, "user_likes": 0},
         "sizes": [{"type": "m", "url": "demo://photo1-small", "width": 130, "height": 87},
                   {"type": "y", "url": "demo://photo1", "width": 807, "height": 538},
                   {"type": "w", "url": "demo://photo1-huge", "width": 2560, "height": 1707}]},
        {"id": 457239002, "owner_id": -200000001, "album_id": 300002, "text": "",
         "date": 1766576400, "likes": {"count": 3, "user_likes": 1},
         "sizes": [{"type": "x", "url": "demo://photo2", "width": 604, "height": 403}]},
        {"id": 457239003, "owner_id": 100000001, "album_id": 300003, "text": "示例照片三：无图降级",
         "date": 1766572800}
    ]})
}

pub fn video_get() -> Value {
    json!({"count": 3, "items": [
        {"id": 456239001, "owner_id": 100000001, "title": "示例视频一：Rust Linux 客户端演示",
         "description": "演示模式示例视频，封面为本地生成图，不联网、不播放真实视频。",
         "duration": 754, "views": 12345, "date": 1766580000,
         "image": [
            {"url": "demo://video1-small", "width": 320, "height": 180},
            {"url": "demo://video1", "width": 800, "height": 450}],
         "player": "https://vk.ru/video_ext.php?oid=100000001&id=456239001"},
        {"id": 456239002, "owner_id": -200000001, "title": "示例视频二：社群短片",
         "description": "时长不足一分钟的示例。",
         "duration": 47, "views": 678, "date": 1766576400,
         "image": [{"url": "demo://video2", "width": 640, "height": 360}]},
        {"id": 456239003, "owner_id": 100000001, "title": "示例视频三：无封面降级",
         "description": "没有封面字段时界面如实占位，标题/时长/播放量仍显示。",
         "duration": 3725, "views": 9, "date": 1766572800}
    ], "profiles": [], "groups": []})
}

pub fn status_get() -> Value {
    json!({"text": "演示模式：这是本地示例状态，未登录任何真实账号"})
}

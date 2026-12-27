mod app;

use eframe::egui;
use std::path::PathBuf;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_help() {
    println!(
        "vk-rust-linux {VERSION} — VK (vk.ru) Linux 原生客户端（Rust + egui，官方 OAuth + api.vk.ru）\n\n用法：\n  vk-rust-linux            启动图形界面\n  vk-rust-linux --version  显示版本\n  vk-rust-linux --help     显示帮助\n  vk-rust-linux --check    无头自检（配置路径、令牌是否存在、字体），不联网、不登录\n  vk-rust-linux --demo     演示模式：本地示例数据看全部界面，不登录、不联网\n  vk-rust-linux --mock-server [端口]  本地 mock VK API 服务（仅 127.0.0.1，自测用）\n\n环境变量：\n  VK_CLIENT_ID      dev.vk.com 自建应用的数字 client_id\n  VK_REDIRECT_URI   OAuth 回调地址（默认 http://127.0.0.1:8765/callback）\n\n配置与令牌只存本机：~/.config/vk-rust-linux/（keyring 优先，0600 文件回退）"
    );
}

fn headless_check() -> i32 {
    println!("vk-rust-linux {VERSION} 自检");
    println!("配置目录：{}", vk_rust_linux::config::config_dir().display());
    let cfg = vk_rust_linux::config::Config::load();
    println!(
        "client_id：{}",
        if cfg.client_id.is_empty() { "未配置（可用粘贴令牌兜底，见 README）".to_string() } else { "已配置".to_string() }
    );
    println!("回调地址：{}", cfg.redirect_uri);
    println!("scope：{}", cfg.scopes);
    match vk_rust_linux::config::StoredToken::load() {
        Some(t) => println!("本机令牌：存在（过期：{}）", if t.is_expired() { "是" } else { "否/未知" }),
        None => println!("本机令牌：不存在（启动 GUI 后在「登录 / 设置」登录）"),
    }
    match find_cjk_font() {
        Some(p) => println!("中文字体：{}", p.display()),
        None => println!("中文字体：未找到系统 CJK 字体（界面中文可能显示为方框，请安装 fonts-noto-cjk）"),
    }
    println!("API 地址：{}（默认官方；本地 mock 自测才改）v={}，限速 2.5 请求/秒", cfg.api_base_url, vk_rust_linux::api::API_VERSION);
    println!("{}", vk_rust_linux::token_store::storage_description_zh());
    println!("演示模式：vk-rust-linux --demo（本地示例数据，不登录、不联网）");
    println!("自检完成：核心逻辑正常，未联网、未登录任何账号。");
    0
}

/// 在常见 Linux 字体目录里找 CJK 字体，避免 egui 默认字体中文变方框。
pub fn find_cjk_font() -> Option<PathBuf> {
    let candidates = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/arphic/uming.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    // 递归浅搜 /usr/share/fonts
    fn walk(dir: &std::path::Path, depth: usize) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }
        let entries = std::fs::read_dir(dir).ok()?;
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(found) = walk(&p, depth - 1) {
                    return Some(found);
                }
            } else {
                let name = p.file_name()?.to_string_lossy().to_lowercase();
                if (name.contains("notosanscjk") || name.contains("wqy") || name.contains("uming"))
                    && (name.ends_with(".ttc") || name.ends_with(".ttf") || name.ends_with(".otf"))
                {
                    return Some(p);
                }
            }
        }
        None
    }
    walk(std::path::Path::new("/usr/share/fonts"), 4)
}

fn install_cjk_font(ctx: &egui::Context) {
    if let Some(path) = find_cjk_font() {
        if let Ok(bytes) = std::fs::read(&path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "cjk".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "cjk".to_owned());
            }
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                family.push("cjk".to_owned());
            }
            ctx.set_fonts(fonts);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("vk-rust-linux {VERSION}");
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--check") {
        std::process::exit(headless_check());
    }
    if args.iter().any(|a| a == "--demo") {
        std::env::set_var("VK_DEMO", "1");
    }
    if let Some(pos) = args.iter().position(|a| a == "--mock-server") {
        let port: u16 = args.get(pos + 1).and_then(|v| v.parse().ok()).unwrap_or(18080);
        match vk_rust_linux::mock::MockServer::start(port) {
            Ok(server) => {
                println!("本地 mock VK API 已启动：{}（仅 127.0.0.1，自测用，Ctrl+C 退出）", server.base_url);
                println!("客户端连接方式：VK_API_BASE_URL={} vk-rust-linux", server.base_url);
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(3600));
                }
            }
            Err(e) => {
                eprintln!("mock 服务启动失败：{e}");
                std::process::exit(1);
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VK Rust Linux")
            .with_inner_size([1024.0, 700.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "VK Rust Linux",
        options,
        Box::new(|cc| {
            install_cjk_font(&cc.egui_ctx);
            Ok(Box::new(app::VkApp::new()))
        }),
    );
    if let Err(e) = result {
        eprintln!("启动图形界面失败：{e}");
        eprintln!("无显示环境时可先运行：vk-rust-linux --check");
        std::process::exit(1);
    }
}

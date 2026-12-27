//! 图片异步加载：下载（限大小）+ 磁盘缓存 + 解码为 RGBA，供 egui 纹理使用。
//! 只下载 API 返回的 https 图片 URL；演示模式的 demo:// URL 在本地生成渐变图，不联网。

use std::path::PathBuf;
use std::time::Duration;

pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

pub fn cache_dir() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_CACHE_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("vk-rust-linux").join("images");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".cache").join("vk-rust-linux").join("images")
}

/// FNV-1a 哈希做缓存文件名（不依赖额外 crate）。
pub fn cache_filename(url: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in url.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}.img")
}

pub fn is_allowed_image_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("demo://")
}

/// 下载并解码图片，返回 (宽, 高, RGBA 像素)。失败返回 Err(中文原因)，界面显示占位。
pub fn load_image_rgba(url: &str) -> Result<(usize, usize, Vec<u8>), String> {
    if let Some(kind) = url.strip_prefix("demo://") {
        return Ok(demo_gradient(kind));
    }
    if !is_allowed_image_url(url) {
        return Err("图片地址不是 https，已拒绝加载".into());
    }
    let cache_path = cache_dir().join(cache_filename(url));
    let bytes = match std::fs::read(&cache_path) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(10))
                .timeout_read(Duration::from_secs(20))
                .user_agent(crate::api::USER_AGENT)
                .build();
            let resp = agent.get(url).call().map_err(|e| format!("图片下载失败：{e}"))?;
            let mut buf = Vec::new();
            use std::io::Read;
            resp.into_reader()
                .take((MAX_IMAGE_BYTES + 1) as u64)
                .read_to_end(&mut buf)
                .map_err(|e| format!("图片读取失败：{e}"))?;
            if buf.len() > MAX_IMAGE_BYTES {
                return Err("图片过大（超过 8MB），已跳过".into());
            }
            if let Some(parent) = cache_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&cache_path, &buf);
            buf
        }
    };
    decode_rgba(&bytes)
}

pub fn decode_rgba(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("图片解码失败：{e}"))?;
    // 限制纹理尺寸，避免超大图吃内存
    let img = if img.width() > 1024 || img.height() > 1024 {
        img.thumbnail(1024, 1024)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    Ok((w, h, rgba.into_raw()))
}

/// 演示模式本地生成的渐变占位图（真实像素，验证渲染管线）。
pub fn demo_gradient(kind: &str) -> (usize, usize, Vec<u8>) {
    let (w, h) = (480usize, 270usize);
    let seed: u32 = kind.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let (r0, g0, b0) = ((seed >> 16) as u8, (seed >> 8) as u8, seed as u8);
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            px.push((r0 as f32 * (1.0 - fx) + 40.0 * fx) as u8);
            px.push((g0 as f32 * (1.0 - fy) + 120.0 * fy) as u8);
            px.push((b0 as f32 * fx + 200.0 * (1.0 - fx)) as u8);
            px.push(255);
        }
    }
    (w, h, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_name_stable_and_distinct() {
        assert_eq!(cache_filename("https://a/1.jpg"), cache_filename("https://a/1.jpg"));
        assert_ne!(cache_filename("https://a/1.jpg"), cache_filename("https://a/2.jpg"));
    }

    #[test]
    fn url_policy() {
        assert!(is_allowed_image_url("https://sun1-1.userapi.com/x.jpg"));
        assert!(is_allowed_image_url("demo://feed1"));
        assert!(!is_allowed_image_url("http://evil.example/x.jpg"));
        assert!(!is_allowed_image_url("file:///etc/passwd"));
    }

    #[test]
    fn demo_gradient_pixels() {
        let (w, h, px) = load_image_rgba("demo://feed1").unwrap();
        assert_eq!((w, h), (480, 270));
        assert_eq!(px.len(), w * h * 4);
    }

    #[test]
    fn decode_png_roundtrip() {
        // 用 image crate 编一个 2x2 PNG 再解码
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let (w, h, px) = decode_rgba(buf.get_ref()).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
    }
}

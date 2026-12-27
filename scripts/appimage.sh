#!/usr/bin/env bash
# 构建 AppImage（附加包；正式包仍是 tar.gz）。需要 tools/appimagetool-x86_64.AppImage
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
rm -rf dist/AppDir
mkdir -p dist/AppDir/usr/bin dist/AppDir/usr/share/applications dist/AppDir/usr/share/icons/hicolor/scalable/apps
cp target/release/vk-rust-linux dist/AppDir/usr/bin/
cp assets/vk-rust-linux.desktop dist/AppDir/usr/share/applications/
cp assets/vk-rust-linux.desktop dist/AppDir/vk-rust-linux.desktop
cp assets/vk-rust-linux.svg dist/AppDir/usr/share/icons/hicolor/scalable/apps/
cp assets/vk-rust-linux.svg dist/AppDir/vk-rust-linux.svg
python3 - <<'PY'
from PIL import Image, ImageDraw
img = Image.new("RGBA", (256, 256), (0, 119, 255, 255))
d = ImageDraw.Draw(img)
d.rounded_rectangle([8, 8, 248, 248], radius=48, fill=(0, 119, 255, 255))
d.text((70, 95), "VK", fill=(255, 255, 255, 255))
img.save("dist/AppDir/vk-rust-linux.png")
PY
printf '#!/bin/sh\nHERE="$(dirname "$(readlink -f "$0")")"\nexec "$HERE/usr/bin/vk-rust-linux" "$@"\n' > dist/AppDir/AppRun
chmod +x dist/AppDir/AppRun
chmod -R a+rX dist/AppDir
ARCH=x86_64 ./tools/appimagetool-x86_64.AppImage --appimage-extract-and-run \
  dist/AppDir "dist/vk-rust-linux-${VERSION}-x86_64.AppImage"
ls -lh "dist/vk-rust-linux-${VERSION}-x86_64.AppImage"

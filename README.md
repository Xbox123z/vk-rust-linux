<div align="center">

# VK Rust Linux

**用 Rust 写的 VK Linux 原生客户端**

官方 OAuth 授权 · 官方 API（`api.vk.ru`）· egui 原生窗口 · 中文界面

[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Linux-blue?logo=linux&logoColor=white)](#快速开始)
[![Release](https://img.shields.io/github/v/release/Xbox123z/vk-rust-linux)](https://github.com/Xbox123z/vk-rust-linux/releases)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

![演示模式截图](demo-screenshot.png)

<sub>演示模式：本地示例数据，未登录任何真实账号</sub>

</div>

---

## 这是什么

VK 的网站本体是闭源的服务器端服务，无法在本地“重写网站本身”。本项目交付的是一个**兼容 VK 官方 API 的 Linux 原生客户端**，复刻主要功能面：

- 注册、登录、验证码、账号解冻全部在 **VK 官方页面**完成
- 本客户端**不收集账号密码**、不模拟网页登录、不绕过验证码 / 解冻 / 风控
- 不冒充官方客户端，正常标识自身 User-Agent，限速 **2.5 请求/秒**
- 遇到风控类错误（6 / 9 / 14 / 17 / 29）**立即停手、不重试**

## 功能一览

| 模块 | 内容 | 官方 API |
| --- | --- | --- |
| 登录 / 注册 | 系统浏览器打开官方注册页 / OAuth 授权页，本地 `127.0.0.1` 回调接回；也可粘贴已有 access token | OAuth |
| 我的主页 | 个人资料、读取 / 设置状态（≤140 字，确认后保存） | `users.get`、`status.get/set` |
| 动态流 | 帖子列表、图片显示、点赞 / 取消点赞 | `newsfeed.get`、`likes.*` |
| 评论 | 查看评论、发表评论（确认防误发） | `wall.getComments`、`wall.createComment` |
| 发帖 | 纯文本发帖；带图片发帖走官方三段式上传 | `wall.post`、`photos.*` |
| 好友 / 社群 | 好友列表、社群列表 | `friends.get`、`groups.get` |
| 消息 | 会话列表、会话历史、发送消息（防重复 / 防误发）、可选 Long Poll | `messages.*` |
| 通知 | 只读通知列表，类型与触发者中文映射 | `notifications.get` |
| 视频 / 音乐 | 只读列表 + 封面，播放跳转 VK 官方页面，不下载转存 | `video.get`、`audio.get` |
| 相册 | 相册与最近照片列表，查看跳转官方页面 | `photos.getAlbums`、`photos.getAll` |
| 搜索 | 搜索用户 | `users.search` |
| 演示模式 | `--demo` 本地示例数据看全部界面，不登录、不联网 | — |
| 本地 Mock | `--mock-server` 起本地 mock VK API（仅 `127.0.0.1`）自测全链路 | — |

其他细节：全部 API 错误中文提示；头像与帖子图片异步加载 + 磁盘缓存，失败显示占位不阻塞界面；令牌优先存系统 keyring（secret-service），不可用时自动回退 0600 权限文件，界面注明当前方式。

## 快速开始

从 [Releases](https://github.com/Xbox123z/vk-rust-linux/releases) 下载发布包：

```bash
tar -xzf vk-rust-linux-0.8.0-linux-x86_64.tar.gz
cd vk-rust-linux-0.8.0-linux-x86_64
./install.sh                  # 安装到 ~/.local，无需 root
vk-rust-linux --check         # 无头自检，不联网
vk-rust-linux --demo          # 先看演示模式（不登录）
vk-rust-linux                 # 启动图形界面
```

依赖：Linux 桌面（X11 或 Wayland）、中文字体（推荐 `fonts-noto-cjk`）、`xdg-open`、`libxkbcommon-x11`。Debian / Ubuntu：

```bash
sudo apt install libxkbcommon-x11-0 fonts-noto-cjk
```

## 从源码构建

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
export PATH="$HOME/.cargo/bin:$PATH"

git clone https://github.com/Xbox123z/vk-rust-linux.git
cd vk-rust-linux
cargo test              # 单元测试 + mock 全链路测试
cargo build --release   # target/release/vk-rust-linux
./scripts/package.sh    # 打包 dist/*.tar.gz
```

## 配置 OAuth 登录

OAuth 授权需要你自己应用的 ID。本项目不内置、不借用任何他人的 client_id / secret：

1. 打开 [dev.vk.com](https://dev.vk.com)，用你的 VK 账号登录，创建应用。
2. 在应用设置里把授权回调地址填为 `http://127.0.0.1:8765/callback`。
3. 记下应用的数字 ID（client_id）和密钥（client_secret）。
4. 启动客户端，在「登录 / 设置」填入后点「官方登录授权」；或用环境变量：

```bash
VK_CLIENT_ID=你的数字ID vk-rust-linux
```

配置存本机 `~/.config/vk-rust-linux/`（0600）；令牌优先存系统 keyring，不可用时回退 0600 文件。

> ⚠️ client_secret 和 access token 不要发给任何人、不要贴到聊天或截图里。

没有 client_id 也可以先用：已经有自己 access token 的，在「登录 / 设置」里粘贴保存即可。注册新账号则点「打开 VK 官方注册页」，在官方页面用手机号完成注册后回客户端授权登录。

默认 scope：`wall,friends,groups,photos,offline,status,messages,video,audio`

注意：`messages`、`newsfeed`、`audio` 等接口对第三方应用有额外平台限制，即使勾了 scope 也可能返回权限错误——这是平台政策，客户端会如实显示中文原因并降级，不会硬闯。

## 关于封控（如实说明）

任何第三方客户端都不能保证“不会被封控”。本项目降低风险的做法：只走官方 OAuth / API、正常标识 User-Agent、限速 2.5 请求/秒、网络错误指数退避、风控类错误立即停手不重试、不批量注册、不刷量、不做自动化骚扰操作。

但平台仍可能因异地 / 新设备登录、短时间频繁操作、账号本身状态等触发验证或冻结。遇到时请按官方页面提示本人完成验证 / 解冻；不要连续重试登录，不要换工具硬闯，那只会加重风控。

## 自测（不用任何真实账号）

已用本地 mock + 演示模式跑通全链路：模拟 OAuth 回调（code / state 校验）→ mock 换令牌 → 令牌落盘 → 重启恢复登录态 → 主页 / 动态 / 好友 / 社群 / 消息 / 搜索 / 发帖 / 带图发帖 / 状态 / 评论 / 点赞 / 通知 / 视频 / 音乐 / 相册 / 长轮询 → 风控错误停手 → 退出清除。`cargo test` 全部通过。

```bash
vk-rust-linux --mock-server 18080
VK_API_BASE_URL=http://127.0.0.1:18080 vk-rust-linux
```

API 地址只允许官方 `https://api.vk.ru` 或本机地址，防止令牌外发；带图发帖的上传地址也只允许 VK 官方域名范围或本机 mock。

## 已知限制

- 无内置视频 / 音乐播放（列表 + 封面已做，播放跳 VK 官方页面）
- 动态流、消息、长轮询受平台第三方权限限制，可能只能降级提示
- keyring 经 `secret-tool`（secret-service）接入；无此工具的环境自动回退 0600 文件
- 真账号登录走官方 OAuth，谁的号谁本人登；本项目不注册假账号、不使用接码号

## 项目结构

```text
src/main.rs         入口：GUI / --version / --help / --check / --demo / --mock-server
src/app.rs          egui 界面（主页 / 动态 / 好友 / 社群 / 消息 / 通知 / 视频 / 音乐 / 相册 / 搜索 / 发帖 / 设置）
src/api.rs          api.vk.ru 客户端（Bearer、限速、退避、错误映射）
src/auth.rs         OAuth URL、localhost 回调、code 换令牌、打开系统浏览器
src/config.rs       配置与令牌本机存储（0600）
src/token_store.rs  令牌 keyring 优先、0600 文件回退
src/models.rs       用户 / 社群 / 会话 / 动态解析与格式化
src/images.rs       图片异步下载 + 磁盘缓存 + 解码（失败占位）
src/demo.rs         内置示例数据（演示模式与 mock 共用，虚构数据）
src/mock.rs         本地 mock VK API 服务（仅 127.0.0.1，自测用）
src/rate_limit.rs   令牌桶限速器
src/error.rs        错误码中文映射与停手策略
assets/             .desktop 与图标
scripts/package.sh  打包脚本
```

## 许可证

[MIT](LICENSE)。VK 是其权利方的商标；本项目为非官方第三方客户端，与 VK 无隶属关系。

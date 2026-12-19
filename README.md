<div align="center">

<img src="docs/assets/logo.png" alt="VooCat" width="380" />

<p>
  <img src="docs/assets/badge-rust.svg" alt="Rust 1.94 · Edition 2024" />
  <img src="docs/assets/badge-platform.svg" alt="Platform Native Win32" />
  <a href="https://github.com/starmoor/VooCat/releases"><img src="docs/assets/badge-binary.svg" alt="Binary 9.22 MiB · Download Release" /></a>
  <img src="docs/assets/badge-mod.svg" alt="Mod Sandbox Lua 5.4" />
</p>

[English](#english)

</div>

桌面宠物一定要套个几百 MB 的浏览器壳、只会在角落播循环动画吗？

**VooCat** 是一个用纯 Rust 与原生 Win32 打造的桌面宠物引擎，第一个形象是一只小猫。它不嵌 WebView、不监听本地端口，单文件 9.22 MiB、静止内存约 20 MiB，双击即可便携运行。

## 核心体验

- **真正活在桌面上的小猫**：程序化矢量渲染配弹簧骨骼混合，不靠贴图帧循环。它能把打开的应用窗口当成地形，自主上跳、跨窗、随窗移动、从窗后探头，也能被鼠标拎起放下。
- **有感知、不打扰**：根据键鼠活跃度、前台应用和空闲状态做出自然反应。焦点进入密码框会自动双爪捂眼并暂停发言，全屏看片或打游戏时自动静默，也支持一键免打扰。所有数据只存本机。
- **可选大模型，离网也完整**：支持 OpenAI 兼容与 Anthropic 接口，接上就能聊天、记事与调用工具；不配 API Key 时自动退回本地规则与内置台词，核心体验不受影响。
- **多只同行与沙箱 Mod**：支持同屏养多只性格独立的猫并互相打招呼、追逐。内置隔离的 Lua 5.4 Mod 沙箱，可安全替换台词、配色、定时提醒或扩展大模型工具。

## 下载与上手

前往 [GitHub Releases](https://github.com/starmoor/VooCat/releases) 直接下载 **`voocat.exe`**（或下载便携压缩包 `voocat-*-windows-x86_64.zip` 解压），**双击即可运行**并开始首次开箱体验，免安装、无黑窗；未签名测试版若弹出 Windows SmartScreen 提示，点 **「更多信息」→「仍要运行」** 即可。左键拖起小猫、双击快捷聊天、右键打开菜单与设置。常用命令行与源码构建方式见文末 [命令与构建](#命令与构建--commands--build)，更多设计细节见 [文档导航](#文档--documentation)。

---

# English

Does a desktop pet have to ship a 100 MB browser runtime just to loop a few sprite frames?

**VooCat** is a lightweight desktop pet engine built with pure Rust and native Win32, starting with a cat. No WebView, no local TCP ports—just a single 9.22 MiB portable executable using ~20 MiB of RAM at idle.

## Highlights

- **Alive on your desktop**: Procedural vector rendering with spring-blended rigging instead of static sprite loops. It treats open application windows as terrain—jumping onto title bars, hopping across windows, peeking from behind edges, and reacting when picked up.
- **Context-aware, never intrusive**: Responds naturally to keyboard/mouse activity, foreground apps, and idle time. Automatically covers its eyes and stays quiet on password fields, goes silent during fullscreen video or games, and supports one-click Do Not Disturb. Everything stays local.
- **Optional LLM, complete offline**: Works with OpenAI-compatible and Anthropic endpoints for chat, memory, and tool use. Without an API key, it runs seamlessly on local rules and built-in lines.
- **Multi-pet & sandboxed Lua mods**: Run multiple independent cats on screen that greet and chase each other. Extend lines, palettes, reminders, or LLM tools safely via an isolated Lua 5.4 sandbox.

## Download & Getting Started

Download **`voocat.exe`** directly (or extract the portable `voocat-*-windows-x86_64.zip`) from [GitHub Releases](https://github.com/starmoor/VooCat/releases) and **double-click to run**—no installer, no console window. Because beta builds are unsigned, Windows SmartScreen may warn on first launch; click **More info → Run anyway**. Drag the cat with left-click, double-click for quick chat, and right-click for menus and settings. See [Commands & Build](#命令与构建--commands--build) and [Documentation](#文档--documentation) below.

---

## 命令与构建 / Commands & Build

### 运行常用命令 / Common CLI (Windows)

```powershell
.\voocat.exe run                  # 启动默认实例 / Launch default instance
.\voocat.exe status --json        # 查询状态 / Inspect status
.\voocat.exe stop                 # 优雅退出 / Graceful stop
.\voocat.exe instance start       # 启动新实例 / Start another pet instance
.\voocat.exe mod init my-cat      # 创建 Mod 模板 / Scaffold a Lua mod
.\voocat.exe selftest --json      # 自检 / Run self-test
```

### 交叉编译与校验 / Cross-Build & Check (macOS → Windows)

需要 Rust `>= 1.94` 与 `mingw-w64` / Requires Rust `>= 1.94` and `mingw-w64`:

```bash
scripts/dev.sh check              # 格式、clippy、单测与红线校验 / Format, lint, tests & checks
scripts/dev.sh build              # 编译 dist/voocat.exe / Build Windows release binary
scripts/dev.sh package            # 打便携发布包 / Build portable zip & sha256
```

## 文档 / Documentation

- [docs/PRODUCT.md](docs/PRODUCT.md) — 产品定位与隐私边界 / Product vision & privacy boundaries
- [ARCHITECTURE.md](ARCHITECTURE.md) — 分层架构与模块边界 / Architecture & crate boundaries
- [docs/MODS.md](docs/MODS.md) — Lua 5.4 Mod 开发指南 / Lua 5.4 Mod guide
- [docs/ROADMAP.md](docs/ROADMAP.md) — 迭代里程碑与当前进展 / Roadmap & status

## 许可证 / License

本项目基于 [GNU General Public License v3.0 (GPL-3.0)](LICENSE) 开源。

Licensed under the [GNU General Public License v3.0 (GPL-3.0)](LICENSE).

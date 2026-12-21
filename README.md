<div align="center">

<img src="docs/assets/logo.png" alt="VooCat" width="380" />

<p>
  <img src="docs/assets/badge-rust.svg" alt="Rust 1.94 · Edition 2024" />
  <img src="docs/assets/badge-platform.svg" alt="Platform Native Win32" />
  <a href="https://github.com/starmoor/VooCat/releases"><img src="docs/assets/badge-binary.svg" alt="Binary ~10 MiB · Download Release" /></a>
  <img src="docs/assets/badge-mod.svg" alt="Mod Sandbox Lua 5.4" />
</p>

[English](#english)

</div>

桌宠不该只是屏幕角落里反复循环的贴图动画。

**VooCat** 是一个用纯 Rust 与原生 Win32 打造的桌面小猫，免安装、双击即跑。每一只小猫都有自己的性格，你和它的每一次交互都会改变它的心情，进而影响它接下来的反应与行为。

## 核心体验

- **真正活在桌面上的小猫**：它会把你打开的窗口当成自己的游乐场——自主跳上窗顶散步、跨窗穿梭、从窗后探头张望；拎起来、摸摸头、丢个毛线球或喂根猫条，它都会按自己的性格和当下心情给出不同回应，还能自由挑选品种与混搭小配饰。
- **顺手的日常陪伴工具**：内置番茄钟、今日便签记事与多样化定时提醒（间隔、每日、单次），安安静静陪你工作和休息。输入密码时会自动双爪捂眼，全屏看片或打游戏时自动静默，所有数据只存本机。
- **可选大模型，离网也完整**：支持接入 OpenAI 兼容与 Anthropic 接口，聊得来还能顺手帮你记事、调动它的情绪与动作；不配 API Key 时自动退回本地规则与内置台词，核心陪伴体验同样完整。
- **开放的 Lua Mod，以及藏在日常里的小惊喜**：内置隔离的 Lua 5.4 Mod 沙箱，可安全扩展台词、配色、定时提醒或大模型工具；至于同屏多只猫凑在一起会发生什么，还有更多没写出来的交互小彩蛋，留给你自己去发现。

## 下载与上手

前往 [GitHub Releases](https://github.com/starmoor/VooCat/releases) 直接下载 **`voocat.exe`**（或下载便携压缩包 `voocat-*-windows-x86_64.zip` 解压），**双击即可运行**并开始首次开箱体验，免安装、无黑窗；未签名测试版若弹出 Windows SmartScreen 提示，点 **「更多信息」→「仍要运行」** 即可。左键拖起小猫、双击快捷聊天、右键打开菜单与设置。常用命令行与源码构建方式见文末 [命令与构建](#命令与构建--commands--build)，更多设计细节见 [文档导航](#文档--documentation)。

---

# English

A desktop pet shouldn't just loop static sprites in the corner of your screen.

**VooCat** is a lightweight desktop cat built with pure Rust and native Win32—portable, no installer, just double-click to run. Every cat has its own personality: how you interact with it shifts its mood, which in turn shapes how it reacts and behaves.

## Highlights

- **Truly alive on your desktop**: It treats your open windows as a playground—hopping onto title bars, strolling across windows, and peeking out from behind edges. Pick it up, pet it, toss a yarn ball, or offer a treat, and it responds according to its personality and mood. You can also choose different breeds and mix-and-match accessories.
- **Everyday desk companion**: Includes a Pomodoro timer, daily sticky notes, and flexible reminders (interval, daily, and one-off) to keep you company while you work and rest. It automatically covers its eyes on password fields, stays quiet during fullscreen video or games, and keeps all data strictly local.
- **Optional LLM, complete offline**: Connect OpenAI-compatible or Anthropic endpoints to chat, remember notes, and naturally influence its mood and actions. Without an API key, it runs seamlessly on local rules and built-in lines.
- **Sandboxed Lua mods & little surprises**: Customize lines, palettes, reminders, or LLM tools safely via an isolated Lua 5.4 sandbox. As for what happens when multiple cats share the same screen—and the many other little interactions tucked away—we'll leave those for you to discover.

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

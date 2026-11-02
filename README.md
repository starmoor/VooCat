<div align="center">

<img src="docs/assets/logo.png" alt="VooCat" width="380" />

会感知、有记忆、可扩展的轻量桌面宠物。纯 Rust 与原生 Win32 实现，不嵌入 WebView、不监听本地 TCP 端口，单个可执行文件即可便携运行。

<img src="docs/assets/badge-rust.svg" alt="Rust 1.94 · Edition 2024" />
<img src="docs/assets/badge-platform.svg" alt="Platform Native Win32" />
<img src="docs/assets/badge-binary.svg" alt="Binary 7.77 MiB" />
<img src="docs/assets/badge-mod.svg" alt="Mod Sandbox Lua 5.4" />

</div>

## 为什么做 VooCat

传统桌面宠物大多停留在循环贴图或笨重的 Electron 壳上。VooCat 围绕三层架构构建：

- **感知层（毫秒级）**：采集鼠标位置与点击、键盘活动量（仅统计活跃度，不记录键入内容）、前台应用、可见窗口几何、显示器 DPI、空闲/锁屏与电源状态。
- **行为层（帧级，单线程确定性内核）**：18 种主行为 + 11 种过程微动作 + 弹簧骨骼混合，零 OS 依赖，支持窗顶多跳、随窗同行、窗后与屏边探头、拎颈拖拽、独立踩奶、敲键盘小桌、输密码捂眼与离场演出。
- **认知层（秒级，可选大模型）**：支持 OpenAI 兼容接口（预设 DeepSeek / 智谱 GLM）与 Anthropic Messages 端点自动识别；没配 API Key 时自动退回本地规则与内置台词，照常可用。

## 核心特性

### 会动、会感知、不打扰
- **程序化矢量猫与骨骼混合**：`tiny-skia` 按需软件渲染，无 GPU 依赖、静止低占用；支持 2.5D 错峰转身、分段眼神跟随、情绪与生理数值驱动。
- **窗口地形与桌面互动**：把可见顶层窗口顶边识别为单向平台，支持自主上跳/跨跳/下跳与多跳路由、随窗平移稳身、窗后/屏边探头、拎颈拖拽与重力落点吸附。
- **隐私与低打扰优先**：焦点进入密码框自动双爪捂眼并暂停注视与发言；全屏视频/游戏自动进入静默模式；支持一键「免打扰」锚定当前位置；所有数据仅存本机，无云同步。
- **首次启动开箱体验**：免安装单 exe，首次运行内置五幕互动开箱流程（包裹、惊逃安抚、铭牌刻字、连接大模型、安家落户），全程可跳过。

### 原生现代 UI 与便携体验
- **Windows 现代原生界面**：参考 macOS 15 Sequoia 克制风格的轻量自绘与原生控件结合，支持毛玻璃质感右键菜单、双击或右键「聊一句」快捷聊天栏、设置面板、调试窗口、Per-Monitor DPI 缩放与跟随系统深浅色热切。
- **单文件便携目录**：数据默认存放在程序同目录的 `data/` 下，按 `VOOCAT_HOME` > `data-dir.txt` > `<exe_dir>\data` > 旧 `%APPDATA%\VooCat` 顺序解析；升级便携版时首次启动自动迁移旧目录数据。
- **多实例同行**：支持同时运行多只性格与档案独立的猫，通过 Windows 命名管道自动选举传感器中枢并实现同屏打招呼、追逐与蹭蹭互动。

### 安全可控的 Lua 5.4 Mod 生态
- **强隔离沙箱**：每个 Mod 独立 Lua 5.4 VM，白名单标准库（无 `io`/`os`/`coroutine`/网络），配备指令预算、100ms 墙钟、内存上限与防 ReDoS 模式匹配步数四道闸。
- **灵活扩展能力**：可替换默认台词（内置 `default-lines` 本身即按 Mod 协议编写）、换配色、注册定时任务、监听桌面信号、扩充人设，或向大模型注册新工具。
- **开箱即用的工具链**：内置 `voocat mod init` 脚手架、`mod check` 静态预检、`mod schema` 清单 Schema 与 `mod export/import` zip 分发；仓库 `examples/mods/` 提供 5 个完整示例（`night-owl`、`polite-cat`、`shadow-cat`、`winter-snow`、`summer-soda`）。

## Windows 实测性能基线

- **最新实机基线（2026-12-17，Windows 11，2.0x DPI，含 4 个 Mod，`glm` 已配置）**：
  - 单文件发布体积：`7.77 MiB`（`8,144,384` 字节，`x86_64-pc-windows-gnu`，LTO thin + strip）
  - 运行实例内存：工作集约 `20.2 MiB` / 私有内存约 `5.95 MiB`
- **历史专项压测基线（2026-12-15，Windows 11 16 核，1.0x–1.5x DPI，release 构建）**：

| 指标 | 实测结果 | 说明 |
|---|---|---|
| 空闲 CPU（全机） | `0.117%`（单核 `1.87%`） | 交互会话实例 `cat-1`，10.025 秒采样累计 `0.1875 s` |
| Headless 自检内存 | 工作集 `5.83 MiB` / 私有 `1.23 MiB` | `voocat selftest --json` |
| 单帧渲染耗时（192×288，1.0x，含中文字体） | 平均 `1.318 ms`，P50 `1.403 ms`，P95 `1.801 ms`，最大 `2.326 ms` | `voocat bench --frames 120 --json` |
| 24 小时模拟长跑压测 | 86,400 步耗时 `42 ms`，私有内存增量 `0` 字节 | `voocat bench --hours 24 --json`，无 panic、队列与数值均有界 |

注：真机桌面连续运行 24 小时的墙钟稳定性尚未实测，目前以 `voocat bench --hours 24` 确定性 24 小时事件回放与实机采样替代验证。

## 快速开始（Windows）

下载或编译得到 `voocat.exe` 后，双击运行或在终端执行：

```powershell
# 启动默认实例 cat-1
.\voocat.exe run

# 查询运行状态 / 优雅退出
.\voocat.exe status --json
.\voocat.exe stop

# 查看或修改设置（音量、静音、免打扰、窗顶地形、开机自启）
.\voocat.exe settings show --json
.\voocat.exe settings set --volume 80 --muted off --dnd off --window-terrain on

# 多实例管理
.\voocat.exe instance list --json
.\voocat.exe instance start
.\voocat.exe instance stop --id cat-2

# 手动定时提醒
.\voocat.exe reminder add --text "喝口水" --every 45m --from 9:00 --to 18:00
.\voocat.exe reminder list

# Mod 开发与管理
.\voocat.exe mod init my-cat
.\voocat.exe mod check .\my-cat
.\voocat.exe mod list
.\voocat.exe mod import .\my-mod.zip

# 自检与性能基准
.\voocat.exe selftest --json
.\voocat.exe bench --hours 24 --frames 120 --json
```

**常用交互**：左键按住拖拽拎起小猫、双击小猫打开快捷聊天栏、右键小猫或系统托盘图标打开菜单（设置、调试窗口、重看开箱、退出）。

发生未捕获崩溃时，脱敏报告会写入 `<数据根>/logs/crash-<时间戳>-<pid>-<序号>.log`；超过 30 天的日志与崩溃报告会在下次启动时自动清理。

## 开发、验证与打包

主构建路径为 macOS 交叉编译至 Windows `x86_64-pc-windows-gnu`（需 Rust `>= 1.94` 与 `mingw-w64`），日常检查与远程真机回路统一经 `scripts/dev.sh` 执行：

```bash
# 全量本地检查：格式、双目标 clippy、单元测试、文件索引与架构/文档红线
scripts/dev.sh check

# 渲染视觉快照回归对比（42 组基线 PNG）
cargo run -q -p xtask -- snapshots --max-channel-diff 0 --max-ratio 0

# 交叉编译 Windows 发布版 dist/voocat.exe
scripts/dev.sh build

# 编译并部署到 Windows 测试机（加 --launch 顺手拉起实例）
scripts/dev.sh deploy --launch cat-1

# 生成便携发布包 dist/voocat-<版本>-windows-x86_64.zip 与 .sha256
scripts/dev.sh package
```

## 项目结构

```text
crates/
├── whisker-core/          # 单线程确定性内核（状态机、地形跳跃、数值情绪、骨骼混合，零 OS 依赖）
├── whisker-render/        # tiny-skia 矢量猫、道具、气泡与 Windows 现代 UI 渲染套件
├── whisker-platform/      # 平台抽象 trait 与跨平台数据结构
├── whisker-platform-win/  # Win32 透明置顶窗、钩子、DWM 窗口枚举、菜单/设置/聊天/调试窗
├── whisker-llm/           # OpenAI 兼容与 Anthropic Messages 流式客户端
├── whisker-mod/           # Lua 5.4 沙箱、权限校验、定时器与 zip 导入导出
├── voocat/                # 可执行入口、CLI、运行时驱动与内置 default-lines Mod
└── xtask/                 # 文件索引生成、架构红线 lint 与视觉快照回归工具
```

## 文档导航

- [docs/PRODUCT.md](docs/PRODUCT.md)：产品定位、三层智能模型、用户故事与隐私边界
- [ARCHITECTURE.md](ARCHITECTURE.md)：分层架构、crate 边界与核心运行契约
- [docs/ACTION_SYSTEM.md](docs/ACTION_SYSTEM.md)：主行为、微动作、调度仲裁与骨骼混合设计
- [docs/TERRAIN_AND_JUMP.md](docs/TERRAIN_AND_JUMP.md)：窗口地形、多跳物理与窗后/屏边探头设计
- [docs/ONBOARDING.md](docs/ONBOARDING.md)：首次启动五幕互动开箱流程
- [docs/MODS.md](docs/MODS.md)：Lua 5.4 Mod 编写指南、沙箱限制与分发规范
- [docs/DECISIONS.md](docs/DECISIONS.md)：关键技术选型与架构决策记录（ADR）
- [docs/ROADMAP.md](docs/ROADMAP.md)：迭代里程碑与当前进展
- [AGENTS.md](AGENTS.md)：协作规范、隐式耦合清单与审查红线

# 技术决策

> 每条写结论、备选、理由、代价。推翻旧决策时新增一条并注明取代哪条。

## ADR-001 宿主语言用 Rust

备选 Go、C#、Electron 或 Tauri、Flutter。

理由：
- 每个实例一个进程，内存基线决定多实例的总占用。Rust 的基线最低，不带运行时与垃圾回收。
- `windows` crate 提供全量 Win32 强类型绑定。分层窗口、WinEvent 钩子、电源通知这类冷门 API 不用手写结构体布局，AI 写码出错面小。
- `Send` 与 `Sync` 把数据竞争挡在编译期。代码由 AI 编写、子代理审查，编译器兜底比事后审查可靠。

代价：编译比 Go 慢；交叉编译要装目标；代码量比 Go 多。

## ADR-002 自绘软件渲染，不用 GPU 也不嵌 WebView

用 tiny-skia 画矢量路径，文字取系统字体，经 `UpdateLayeredWindow` 上屏。

- 形象是**程序化矢量骨架**。身体、头、耳、眼、尾、腿各是带参数的图元，动画就是参数随时间变化。分辨率无关、内存极小，mod 用 JSON 就能定义新形象与动作。PNG 序列帧形象包作为第二种格式后补。
- 按需渲染。画面不变就不重绘，静止时 CPU 归零。

否决 Electron 与 Tauri：每个 WebView 进程几十到上百 MB，多实例直接不可接受。否决 Flutter：mod 脚本难以嵌入，Windows 侧还要 C++ 工具链。

## ADR-003 mod 脚本用 Lua 5.4，经 mlua 嵌入

备选 QuickJS、Boa、Wasmtime、Rhai。

- Lua 是游戏 mod 的事实标准，VM 约 200 KB，启动快，用户和大模型都写得动。
- mlua 成熟，沙箱手段齐全：指令预算 hook 防死循环、内存上限、标准库裁剪、环境隔离。
- mod 另有一层权限清单：`render`、`behavior` 默认放行，`net`、`llm`、`fs`、`system` 需声明并在导入时确认。

代价：Lua 是 C 代码，交叉编译依赖 mingw。

## ADR-004 大模型走 OpenAI 兼容接口

`chat/completions` 加 `tools`，SSE 流式。预设 DeepSeek 与 GLM 两家的 base URL 与模型，base URL 可改，其他兼容服务也能接。HTTP 用 ureq 加 rustls，纯 Rust 无 C 依赖。

大模型看到的能力清单由注册表在运行时生成，不是写死的。

## ADR-005 存储用文件，不引 SQLite

配置 TOML，实例状态 JSON，使用记录与对话按天 JSONL。数据量是每天几千行的量级，文件足够。SQLite 要带 C 工具链，会把交叉编译链拉长一截。

## ADR-006 进程间通信用命名管道

NDJSON 帧。最老的实例充当传感器中枢，负责焦点、空闲、电源这些全局采集并广播；中枢退出时其余实例重新选举。不开放 TCP 端口。

## ADR-007 内核是单线程确定性状态机

事件进、效果出。`World::handle(event) -> Vec<Effect>`，平台层只负责把 OS 事件翻译进来、把效果执行出去。网络、管道、定时器在线程里跑，结果经 channel 回主线程。内核不碰 OS，headless 可测。

## ADR-008 代码前缀去产品化

引擎 crate 一律 `whisker-` 前缀，`voocat` 只出现在可执行文件、产品展示名和数据目录。产品将来改名只动这几处。

## ADR-009 构建路径

主路径：Mac 交叉编译到 `x86_64-pc-windows-gnu`，mingw-w64 已由 brew 装好。备选：在 Windows 上用 MSVC 原生构建，MSVC 14.50 与 SDK 10.0.26100 都在。

Mac 的 rustc 比 Windows 旧，2026-12-15 实测是 1.94.1 对 1.100.1。遇到依赖的最低版本要求时，用 `rust-toolchain.toml` 给本项目单独钉版本，不动全局默认工具链。

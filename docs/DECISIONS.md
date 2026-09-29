# 技术决策

> 每条写结论、备选、理由、代价。推翻旧决策时新增一条并注明取代哪条。

## ADR-001 宿主语言用 Rust

备选 Go、C#、Electron 或 Tauri、Flutter。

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
- mod 另有一层权限清单，不在这条里定，见 ADR-010。这里最初设想的 `render`、`behavior`、`net`、`llm`、`fs`、`system` 已被它取代。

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

## ADR-010 mod 站在 Event 与 Effect 之外，只经宿主接口说话

ADR-003 定了脚本语言，这里定边界。备选：把 Lua VM 塞进内核，让 mod 直接读写 `World`。

- mod 不进内核。内核仍是单线程确定性状态机，mod 与大模型一样从外面接进去：读现状、交意图，意图再翻成 Event 喂回内核。mod 写坏了，内核的状态不会坏。
- 一个 mod 一个 Lua VM。全局表互相看不见，指令预算与内存上限按 VM 算，权限也按 VM 查。
- 标准库按白名单装，只放 `table`、`string`、`utf8`、`math`。`io`、`os`、`require`、`dofile`、`load` 一概不给：2026-12-15 实测 mlua 的 `ALL_SAFE` 仍带着它们。`coroutine` 也不给：指令预算的 hook 按线程挂，mod 自己开协程就绕过去了。
- mod 只认一个入口表 `voocat`。登记类在加载时调：`voocat.tool`、`voocat.on`、`voocat.every`、`voocat.look`、`voocat.persona`。动作类在回调里调：`voocat.say`、`voocat.act`、`voocat.set_reminder`、`voocat.remember`、`voocat.state`、`voocat.read`。没有登记的能力调不到，动作类逐个查权限。
- 权限在 `mod.toml` 里声明：`speak`、`act`、`reminders`、`memory`、`state`、`assets`、`appearance`。登记工具不需要权限，工具体里能做什么由这几项决定。
- mod 的工具直接进大模型的工具表。大模型不需要知道哪个工具是谁提供的，mod 加一项本事，猫就多一项本事。工具名是 `<mod id>__<工具名>`，不用点：OpenAI 兼容接口对函数名的通行校验是 `^[a-zA-Z0-9_-]{1,64}$`，带点可能让整条请求被拒，一装 mod 所有聊天都失败。两家是否真会拒未实测，改名的代价很小，按最严的来。id 最多 32、工具名最多 29，整份名字不超过 64。
- 定时器按单调时钟算间隔，不看墙钟。系统时间被调过、跨时区都不该让定时器提前或迟到。
- 形象先做成配色包：`voocat.look` 覆盖 `Look` 的八个颜色，加上 `voocat.read` 读自己目录里的素材。
- 分发用一个目录：`mod.toml` 加 `init.lua` 加素材，放进 `<数据根>/mods/<id>/`。导入导出打成单个 zip 文件，读写用纯 Rust 的 miniz_oxide，不引整条 zip 依赖链。
- 防失控四道闸：指令预算靠 `set_hook` 每一万条指令查一次，超了抛错；内存上限靠 `set_memory_limit`；`string.find` 这类模式匹配是 C 里跑的，hook 不响，所以被查的字符串超过 8 KB 直接拒掉；一次回调出错只作废这一次，连续五次才把这个 mod 停到下次重载。四道闸都有 `whisker-mod` 的单元测试。2026-12-15 在暂存区里把测试可执行文件放到 Windows 上跑过，20 个全过，crate 随 R6a 并入仓库。
- 内存花得起：2026-12-15 在 Windows 上实测，每个 VM 约 70 KB，装 20 个 mod 工作集从 3.7 MB 涨到 5.0 MB。多花的这点内存换来了实现简单。
- R6a、R6b 都不给 mod 网络。联网的 mod 等有了明确的用途和审核方式再说，现在放行等于给任意脚本开一个往外发数据的口子。
- 整套换角色要换绘制代码，留到形象包格式定了再做。

## ADR-011 免安装的单个 exe，开箱放在首次启动里

备选：做安装器，把开箱流程做成安装向导。

- 不做安装器。桌面宠物的用户预期是下载即用：一个 exe 放哪都能跑，数据跟着 `VOOCAT_HOME` 走，升级就是换文件。
- 开箱流程不靠安装器。它填的是应用数据，写路径的逻辑与运行时是同一套。免安装的用户没有安装器，照样要走。流程改了跟着 exe 发版就行。细节见 `docs/ONBOARDING.md`。
- 开机自启由程序自己写当前用户下的 Run 注册表项来实现，不需要安装器，也不需要管理员权限。排在 R8。
- 代码签名是另一件事。没签名的 exe 双击会弹 SmartScreen 警告，与有没有安装器无关。
- 安装器留作以后的可选项，要开始菜单快捷方式或要进微软商店时再考虑。

# 架构

> 给 AI 和新读者的地图：先看分层与数据边界，再按文件索引定位。索引由 `cargo run -p xtask -- index` 生成，别手改表格。

## 1. 分层与数据边界

内核是单线程确定性状态机，数据单向流动：

```
窗口消息 / 节拍 / 控制通道 ──Event──▶ whisker-core 的 World ──Effect──▶ 运行时执行
                                              ▲     │
                                    mod 与大模型也走同一对 Event / Effect
```

| 层 | crate | 能依赖 | 不能做 |
|---|---|---|---|
| 内核 | whisker-core | 无依赖 | 碰文件、网络、窗口。`Pose` 放这里，它是内核算出来的状态 |
| 渲染 | whisker-render | core | 碰 OS，决定什么时候画 |
| 契约 | whisker-platform | core、render | 出现任何 OS 类型。`Surface` 与 `ControlListener` 是运行时认得的全部平台能力 |
| 平台 | whisker-platform-win | platform、render、core、windows crate | 写业务判断，只翻译事实与执行效果 |
| 产品 | voocat | 以上全部 | 把业务写进命令文件。主循环在 `runtime` |

运行时主循环在 `voocat/src/runtime`，每一轮做三件事：

1. `surface.pump` 等窗口消息，超时值取自内核的 `ms_until_wake`。
2. 把控制请求、窗口事件、节拍依次翻成 Event 喂给 `World`。
3. 逐个执行 Effect：挪窗、切穿透、抓鼠标、渲染上屏、弹菜单、退出。

数据所有权：

- 位置、穿透状态、动画状态归 `World`，只有主线程能改。
- 最近一帧的像素归运行时，命中测试用它。
- 控制通道的线程只做转发。回复由主循环生成，管道线程最多等 5 秒。
- 跨实例的数据归共享目录，传感器中枢是唯一写者。
- 大模型 key 只存全局配置，实例档案里不存。

## 2. 时间与帧率

- `MonoMs`：进程内单调毫秒，只用于间隔与超时。
- `UnixMs`：墙钟毫秒，用于落盘与时间语义。内核的墙钟由启动时刻加单调流逝推算，系统时间被回拨也不会倒流。
- 本地日与本地时刻由 `local_parts(unix, offset)` 算，偏移由平台层按时刻给出，内核不算时区。
- 帧率不固定。`World::ms_until_wake` 给出下一次醒来的时间：静止约 12 帧，眨眼约 30 帧，光标贴着猫时每 16 毫秒轮询一次。

## 3. 控制协议

- 命名管道 `\\.\pipe\voocat-<id>`，一行 JSON 请求换一行 JSON 回复。第一个建出管道的实例独占这个 id，所以同 id 只能起一个实例。
- 命令有 status、stop、shot、frame，以及测试用的 sim-cursor、sim-drag、sim-release。定义在 `runtime/control.rs`。
- 从 SSH 的 session 0 可以直接连交互会话里实例的管道。
- `sim-*` 是往运行时注入事件的入口，事件回放测试也从这里进。

## 4. 构建与部署

全部走 `scripts/dev.sh`，命令清单见 `AGENTS.md`。

## 5. 硬红线与暗坑

- SSH 在 session 0。`CreateWindowExW`、`GetCursorPos`、整屏 BitBlt 一律被拒绝，带窗口的实例只能经 `dev.sh launch` 投到交互会话。
- 交互会话若是断开连接的 RDP 会话，同样没有输入桌面：光标查询报拒绝访问，整屏截取报句柄无效。实例会降级成不跟随鼠标。验证上屏用 `voocat frame`，验证交互用 `sim-*`。真实鼠标消息这条路径要在会话连着时验。
- 计划任务的用户要写成 `COMPUTERNAME\USERNAME`，SSH 会话里 `USERDOMAIN` 不可用。用 `LogonType Interactive` 加 `RunLevel Limited`，`ExecutionTimeLimit` 设为零。
- tiny-skia 的 `post_*` 表示后执行：`a.post_concat(b)` 先 a 后 b，与 Skia 的同名方法含义相反。拼变换时从左往右读就是执行顺序。
- `Canvas::clipped` 里的内容与裁剪形状共用同一个局部坐标系，靠 view 变换跟随。闭包里画的东西必须用裁剪形状的坐标，不能用画布坐标。
- 点击穿透靠切 `WS_EX_TRANSPARENT`。`WM_NCHITTEST` 返回 `HTTRANSPARENT` 依据 Win32 文档只对同线程窗口生效，未实测。
- windows crate 0.101：`PrintWindow` 与 `PRINT_WINDOW_FLAGS` 在 `Win32::Storage::Xps`，`BOOL`、`HRESULT`、`PCWSTR` 在 `windows::core`，`CreateNamedPipeW` 直接返回句柄不返回 Result。
- 正在运行的 exe 不能被覆盖。`dev.sh push` 会先停默认 id 的实例。
- 帧与轮询是两回事。`ms_until_wake` 取“到下一帧”与“轮询间隔”里更早的，`tick_due` 才决定要不要推进节拍；窗口消息与轮询会把主循环提前叫醒，那时只更新状态，不多画帧。
- 猫朝左时整只镜像，头在窗口的另一侧。`World::head_center` 跟着翻，画脸时的视线偏移也要翻。
- 窗口带 `WS_EX_NOACTIVATE`，永远是后台窗口，抓不到窗口外的松开事件。拖动期间轮询左键状态，发现松手就补 `DragEnd`。真实拖动未实测，交互会话是断开状态。
- 菜单会把窗口提到前台，关掉后要把前台还给之前的窗口，否则键盘落到猫身上。
- 控制管道显式设安全描述符，只放行本用户、SYSTEM 与管理员。默认描述符放行所有账户。
- 退出前等 200 毫秒，让管道线程把最后一句回复写完。
- `scripts/dev.sh run` 在远端命令末尾加 `exit $LASTEXITCODE`，pwsh 自己的退出码不跟原生命令走，不加的话 2、3、4 都到不了 Mac。

## 6. 文件索引

<!-- index:start -->
| 文件 | 职责 | 行数 |
|---|---|---|
| **voocat** | | |
| crates/voocat/src/cli.rs | 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。 | 337 |
| crates/voocat/src/commands/control.rs | status、stop、shot、frame 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。 | 215 |
| crates/voocat/src/commands/mod.rs | 子命令实现。每个命令一个文件，对外只有 `run`。 | 17 |
| crates/voocat/src/commands/render.rs | render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。 | 69 |
| crates/voocat/src/commands/selftest.rs | selftest：headless 自检，不建窗口。每项检查有名字、结果与细节，`--json` 给 AI 读。 | 146 |
| crates/voocat/src/main.rs | 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。 | 18 |
| crates/voocat/src/pngutil.rs | PNG 输出。tiny-skia 的像素是预乘 alpha，写文件前要还原成普通 alpha，否则抗锯齿边缘发暗。 | 23 |
| crates/voocat/src/runtime/control.rs | 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。 | 354 |
| crates/voocat/src/runtime/mod.rs | 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。 | 553 |
| crates/voocat/src/runtime/tests.rs | 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。 | 241 |
| **whisker-core** | | |
| crates/whisker-core/src/anim.rs | 动画状态：呼吸、眨眼时间表、视线与朝向。R3 会扩成完整的行为动画库。 | 162 |
| crates/whisker-core/src/effect.rs | 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。 | 31 |
| crates/whisker-core/src/event.rs | 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。 | 42 |
| crates/whisker-core/src/geom.rs | 几何：整数像素的点与矩形。内核与平台层共用的纯数据，坐标都是屏幕物理像素。 | 113 |
| crates/whisker-core/src/lib.rs | 引擎内核：事件与效果模型、几何、姿态、动画、世界状态机、时间、日志、目录约定。 | 12 |
| crates/whisker-core/src/logging.rs | 日志：JSON 行，同时写 stderr 与日志文件。带 target 字段，AI 用一条命令就能按模块过滤。 | 150 |
| crates/whisker-core/src/paths.rs | 目录约定。环境变量 `VOOCAT_HOME` 可整体改道，测试与便携模式靠它。 | 153 |
| crates/whisker-core/src/pose.rs | Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。 | 101 |
| crates/whisker-core/src/time.rs | 时间约定：内核只认两种毫秒数，进程内单调时钟和墙钟。间隔与超时用前者，落盘和时间语义用后者。 | 142 |
| crates/whisker-core/src/world.rs | World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。 | 444 |
| **whisker-platform** | | |
| crates/whisker-platform/src/headless.rs | Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。 | 87 |
| crates/whisker-platform/src/info.rs | 平台查到的静态事实：会话、内存、显示器。全是纯数据，不含任何 OS 类型，方便落日志与断言。 | 112 |
| crates/whisker-platform/src/lib.rs | 平台抽象：内核、运行时与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。 | 6 |
| crates/whisker-platform/src/platform.rs | Platform trait。内核与运行时只通过它拿事实、下命令，拿到的都是纯数据，失败走 io::Error。 | 54 |
| crates/whisker-platform/src/surface.rs | Surface：宠物窗口的抽象。运行时只认这个 trait，Windows 与 macOS 各自实现。 | 64 |
| **whisker-platform-win** | | |
| crates/whisker-platform-win/src/capture.rs | 屏幕截取：把屏幕上一块矩形抓成 Frame。会话没有连着显示设备时整屏抓取会失败， | 125 |
| crates/whisker-platform-win/src/input.rs | 鼠标与键盘的原始输入查询。R1 只有光标位置与左键状态，全局钩子与空闲时间在 R2 加。 | 23 |
| crates/whisker-platform-win/src/lib.rs | Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。 | 30 |
| crates/whisker-platform-win/src/memory.rs | 进程内存占用。给 status 与 selftest 报数，判断“内存占用低”靠它。 | 31 |
| crates/whisker-platform-win/src/monitors.rs | 显示器：边界、工作区、哪块是主屏。坐标是物理像素，前提是进程已声明按显示器 DPI 感知。 | 51 |
| crates/whisker-platform-win/src/pipe.rs | 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。 | 170 |
| crates/whisker-platform-win/src/platform.rs | WinPlatform：把会话、内存、时区、显示器、光标拼起来交给 Platform trait。 | 72 |
| crates/whisker-platform-win/src/security.rs | 管道的安全描述符：只许本用户、SYSTEM 与管理员连上来。 | 104 |
| crates/whisker-platform-win/src/session.rs | 会话与权限：进程在哪个会话、是否在交互桌面、是否提权。SSH 会话里 interactive 为 false。 | 75 |
| crates/whisker-platform-win/src/timezone.rs | 本地时区：按给定墙钟时刻算偏移，夏令时交给系统，不自己维护时区表。 | 44 |
| crates/whisker-platform-win/src/window.rs | 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。 | 511 |
| **whisker-render** | | |
| crates/whisker-render/src/canvas.rs | Canvas：tiny-skia 的薄封装。统一线型、路径构造与裁剪，画法代码只管形状与颜色。 | 330 |
| crates/whisker-render/src/cat.rs | 默认猫的程序化画法。坐标是 192×192 的逻辑画布，猫朝右站着，朝左时整体镜像。 | 391 |
| crates/whisker-render/src/frame.rs | Frame：一块预乘 alpha 的 RGBA 像素，内核与平台层之间搬运画面的唯一格式。 | 136 |
| crates/whisker-render/src/lib.rs | 渲染：把姿态画成预乘 RGBA 像素。纯计算，不碰 OS，headless 与各平台共用。 | 5 |
| **xtask** | | |
| crates/xtask/src/main.rs | 仓库工具：生成并校验 ARCHITECTURE.md 的文件索引。`cargo run -p xtask -- index [--check]`。 | 153 |
<!-- index:end -->

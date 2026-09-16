# 架构

> 给 AI 和新读者的事先地图：先看分层与数据边界，再按文件索引定位。文件索引由 `cargo run -p xtask -- index` 生成，别手改表格。

## 1. 分层与数据边界

内核是单线程确定性状态机，数据单向流动：

```
OS 与 IO 线程 ──Event──▶ whisker-core ──Effect──▶ 平台层执行
                             ▲    │
                     mod 与大模型也走同一对 Event / Effect
```

| 层 | crate | 能依赖 | 不能做 |
|---|---|---|---|
| 内核 | whisker-core | 无 OS 依赖 | 碰文件、网络、窗口 |
| 契约 | whisker-platform | whisker-core | 出现任何 OS 类型 |
| 平台 | whisker-platform-win | platform、core、windows crate | 写业务判断，只翻译事实与执行效果 |
| 产品 | voocat | 以上全部 | 把业务写进命令文件 |

数据所有权：
- 数值、行为状态、记忆归内核，只有主线程能改。
- 跨实例的数据归共享目录，传感器中枢是唯一写者。
- 大模型 key 只存全局配置，实例档案里不存。

## 2. 时间约定

- `MonoMs`：进程内单调毫秒，只用于间隔与超时。
- `UnixMs`：墙钟毫秒，用于落盘与时间语义。
- 内核的墙钟由启动时刻加单调流逝推算，系统时间被回拨也不会倒流。
- 本地日与本地时刻由 `local_parts(unix, offset)` 算，偏移由平台层按时刻给出，内核不算时区。

## 3. 构建与部署命令

全部走 `scripts/dev.sh`，见 `AGENTS.md`。

## 4. 硬红线与暗坑

- SSH 落在 session 0，没有可见桌面。窗口、钩子的验证必须把实例投到交互会话里做。
- `selftest` 不能依赖桌面可见。

## 5. 文件索引

<!-- index:start -->
| 文件 | 职责 | 行数 |
|---|---|---|
| **voocat** | | |
| crates/voocat/src/cli.rs | 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。 | 63 |
| crates/voocat/src/commands/mod.rs | 子命令实现。每个命令一个文件，对外只有 `run`。 | 15 |
| crates/voocat/src/commands/selftest.rs | selftest：headless 自检，不建窗口。每项检查有名字、结果与细节，`--json` 给 AI 读。 | 146 |
| crates/voocat/src/main.rs | 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。 | 16 |
| **whisker-core** | | |
| crates/whisker-core/src/effect.rs | 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。 | 15 |
| crates/whisker-core/src/event.rs | 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。 | 11 |
| crates/whisker-core/src/lib.rs | 引擎内核：事件与效果模型、时间、日志、目录约定。不碰 OS，headless 可测。 | 7 |
| crates/whisker-core/src/logging.rs | 日志：JSON 行，同时写 stderr 与日志文件。带 target 字段，AI 用一条命令就能按模块过滤。 | 138 |
| crates/whisker-core/src/paths.rs | 目录约定。环境变量 `VOOCAT_HOME` 可整体改道，测试与便携模式靠它。 | 119 |
| crates/whisker-core/src/time.rs | 时间约定：内核只认两种毫秒数，进程内单调时钟和墙钟。间隔与超时用前者，落盘和时间语义用后者。 | 142 |
| **whisker-platform** | | |
| crates/whisker-platform/src/headless.rs | Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。 | 42 |
| crates/whisker-platform/src/info.rs | 平台查到的静态事实：会话、内存。全是纯数据，不含任何 OS 类型，方便落日志与断言。 | 17 |
| crates/whisker-platform/src/lib.rs | 平台抽象：内核与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。 | 5 |
| crates/whisker-platform/src/platform.rs | Platform trait。内核只通过它拿事实，拿到的都是纯数据，失败走 io::Error。 | 18 |
| **whisker-platform-win** | | |
| crates/whisker-platform-win/src/lib.rs | Windows 平台实现：会话与权限、内存、时区。非 Windows 目标上整个 crate 为空，靠 cfg 隔离。 | 14 |
| crates/whisker-platform-win/src/memory.rs | 进程内存占用。给 status 与 selftest 报数，判断“内存占用低”靠它。 | 29 |
| crates/whisker-platform-win/src/platform.rs | WinPlatform：把会话、内存、时区拼起来交给 Platform trait。后续的窗口、钩子、电源也挂在这里。 | 30 |
| crates/whisker-platform-win/src/session.rs | 会话与权限：进程在哪个会话、是否在交互桌面、是否提权。SSH 会话里 interactive 为 false。 | 75 |
| crates/whisker-platform-win/src/timezone.rs | 本地时区：按给定墙钟时刻算偏移，夏令时交给系统，不自己维护时区表。 | 41 |
| **xtask** | | |
| crates/xtask/src/main.rs | 仓库工具：生成并校验 ARCHITECTURE.md 的文件索引。`cargo run -p xtask -- index [--check]`。 | 146 |
<!-- index:end -->

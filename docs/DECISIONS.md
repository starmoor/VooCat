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

`chat/completions` 加 `tools`，SSE 流式。预设 DeepSeek 与 GLM 两家的 base URL 与模型，base URL 可改，其他兼容服务也能接；`whisker-llm/src/provider.rs` 亦已支持 Anthropic Messages 协议端点自动识别（`/anthropic` 或 `/v1/messages`，`506936f`）。HTTP 用 ureq 3 加 rustls（默认同时启用 `gzip`）；注意 `rustls 0.23` 默认加密后端为 `aws-lc-rs`（含少量 C/asm，已在 Mac 交叉编译与离线缓存中就绪），并非严格零 C 依赖。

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

Mac 的 rustc 比 Windows 旧，2026-12-15 实测是 1.94.1 对 1.100.1。遇到依赖的最低版本要求时，用 `rust-toolchain.toml` 给本项目单独钉版本，不动全局默认工具链。当前**不**新增 `rust-toolchain.toml`：若钉死为 `1.94.1` 会阻断 Windows 侧已装 `1.100.1` 的离线原生构建；根 `Cargo.toml` 的 `rust-version = "1.94"` 负责声明最低支持版本，但它只拦截更旧编译器，无法阻止在 Windows `1.100.1` 上误用 1.95–1.100 新 API/语法，MSRV 合规仍须靠 Mac `1.94.1` 侧编译/CI 兜底。

## ADR-010 mod 站在 Event 与 Effect 之外，只经宿主接口说话

ADR-003 定了脚本语言，这里定边界。备选：把 Lua VM 塞进内核，让 mod 直接读写 `World`。

- mod 不进内核。内核仍是单线程确定性状态机，mod 与大模型一样从外面接进去：读现状、交意图，意图再翻成 Event 喂回内核。mod 写坏了，内核的状态不会坏。
- 猫的默认台词也不进内核。内核只决定什么时候想说话、想说的是哪一类，交出带着原因的说话意图；话是内置 mod `default-lines` 的 speech 钩子给的。停掉它猫就只剩动作，换一份同 id 的 mod 就换一种说话风格。备选是把台词留在内核里再用开关切换，那样“卸掉它猫就只剩动作”做不到，默认内容也没法照 mod 的格式写。
- 一个 mod 一个 Lua VM。全局表互相看不见，指令预算与内存上限按 VM 算，权限也按 VM 查。内置 mod 走同一个沙箱，不给更松的。
- 标准库按白名单装，只放 `table`、`string`、`utf8`、`math`。`io`、`os`、`require`、`dofile`、`load` 一概不给：2026-12-15 实测 mlua 的基础库带着 `load`、`loadfile`、`dofile`，mod 能读盘上任何文件并执行。`coroutine` 也不给：指令预算的 hook 按线程挂，mod 自己开协程就绕过去了。
- mod 只认一个入口表 `voocat`。登记类在加载时调：`voocat.tool`、`voocat.on`、`voocat.every`、`voocat.look`、`voocat.persona`。动作类在回调里调：`voocat.say`、`voocat.act`、`voocat.set_reminder`、`voocat.remember`、`voocat.state`、`voocat.read`。没有登记的能力调不到，动作类逐个查权限。
- 权限在 `mod.toml` 里声明：`speak`、`act`、`reminders`、`memory`、`state`、`assets`、`appearance`。登记工具、钩子、定时器、人设不需要权限，钩子与工具体里能做什么由这几项决定。speech 钩子交回一句新话也是说话，要 `speak`。
- mod 的工具直接进大模型的工具表。大模型不需要知道哪个工具是谁提供的，mod 加一项本事，猫就多一项本事。工具名是 `<mod id>__<工具名>`，不用点：OpenAI 兼容接口对函数名的通行校验是 `^[a-zA-Z0-9_-]{1,64}$`，带点可能让整条请求被拒，一装 mod 所有聊天都失败。两家是否真会拒未实测，改名的代价很小，按最严的来。id 最多 32、工具名最多 29，整份名字不超过 64。
- 定时器按单调时钟算间隔，不看墙钟。系统时间被调过、跨时区都不该让定时器提前或迟到。
- 形象先做成配色包：`voocat.look` 覆盖 `Look` 的八个颜色，加上 `voocat.read` 读自己目录里的素材。颜色只认 `#RRGGBB`，颜色名、透明度、CSS 写法一概不认，各家工具画得不一样。
- 分发用一个目录：`mod.toml` 加 `init.lua` 加素材，放进 `<数据根>/mods/<id>/`。导入导出打成单个 zip，压缩与校验和用 flate2，zip 容器自己读写，只认不加密、不分卷、不用 zip64 的包，不引整条 zip 依赖链。解包时每条路径都过检查，压缩包是别人发来的。
- 内置 mod 编进可执行文件，盘上同 id 的目录压过它。装载顺序是盘上的在前、内置的在后，speech 钩子装在前面的说了算，用户放的 mod 该压过随程序发的那份。停用做成 mods 目录里的 `<id>.disabled` 记号文件，不做配置表，免得再管两个进程同时改一张表。
- 一个实例最多装 32 个 mod，位子先留给内置的。每个 mod 的工具、钩子、定时器、人设各有登记上限。重载时每个 mod 的入口脚本都要跑一遍，不封顶的话重载时长没有界。
- 防失控的闸，每道都有 `whisker-mod` 的测试：
  - 指令预算靠 `set_hook` 每一千条指令查一次；另挂调用钩子看墙钟，一次回调超过 100 毫秒作废。只数指令拦不住 C 函数，排一张大表只算几条指令。
  - `pcall` 与 `xpcall` 是包过的，闸抛出的错接不住，不然 `while true do pcall(f) end` 在预算用完之后停不下来。
  - 内存上限靠 `set_memory_limit`。
  - 模式匹配是自己照 `lstrlib.c` 移植的实现，走模式的匹配数步数，上限 100 万步。病态模式在 C 实现里回溯是循环，8 KB 的串也能跑五秒以上，长度上限不够用。被查的字符串超过 8 KB 不给走模式。
  - `__gc` 挂不上。Lua 跑析构函数时 hook 不响。
  - 一次回调出错只作废这一次，连续五次才把这个 mod 停到下次重载，它的工具同时从大模型的工具表里撤走。
- 2026-12-15 在 Windows 上实测，每个 VM 约 70 KB，装 20 个 mod 工作集从 3.7 MB 涨到 5.0 MB；装着两个 mod 的实例工作集 10.4 到 11.7 MB，没装是 9.3 MB。多花的这点内存换来了实现简单。
- R6a、R6b 都不给 mod 网络。联网的 mod 等有了明确的用途和审核方式再说，现在放行等于给任意脚本开一个往外发数据的口子。
- 整套换角色要换绘制代码，留到形象包格式定了再做。

## ADR-011 免安装的单个 exe，开箱放在首次启动里

备选：做安装器，把开箱流程做成安装向导。

- 不做安装器。桌面宠物的用户预期是下载即用：一个 exe 放哪都能跑，数据目录解析优先级已更新为 `VOOCAT_HOME` > `data-dir.txt` > 程序旁 `data/` > 旧用户目录回退（`ae422b9`），升级就是换文件。
- 开箱流程不靠安装器。它填的是应用数据，写路径的逻辑与运行时是同一套。免安装的用户没有安装器，照样要走。流程改了跟着 exe 发版就行。细节见 `docs/ONBOARDING.md`。
- 开机自启由程序自己写当前用户下的 Run 注册表项来实现，不需要安装器，也不需要管理员权限。排在 R8。
- 代码签名是另一件事。没签名的 exe 双击会弹 SmartScreen 警告，与有没有安装器无关。
- 安装器留作以后的可选项，要开始菜单快捷方式或要进微软商店时再考虑。

## ADR-012 动作系统与窗口地形采用轻量化两层架构与单向平台

备选：（1）引入完整行为树（BT）/ GOAP 与外部 JSON/YAML 关键帧编辑器，或允许 Lua mod 每帧回调驱动动作；（2）为窗口交互引入完整 2D 刚体物理引擎、全局 `EVENT_OBJECT_LOCATIONCHANGE` 钩子与 `SetWindowPos` 动态降 Z 序。

- **主行为 + 双槽位微动作 + 骨骼混合**：内核维持 ~15–20 个主行为规模，用静态零堆分配 `BehaviorSpec`、类型安全 `ActionPayload`、定长 `ActionPlan`（当前 `MAX_PLAN_STEPS = 12`）、5 档 `Priority` 与双槽位（`Detail`/`Expressive`）精确泊松竞争 `MicroRunner` 足以覆盖日常、互动、拖拽与插曲需求；跨姿态连续性继续全部交给 `RigBlender` 弹簧惯性，不维护 $O(N^2)$ 过渡表。
- **守住 ADR-007 与 ADR-010**：动作曲线保持 Rust 纯函数、零外部依赖与严格确定性；mod 不进入 60fps 帧循环，只通过 `voocat.act` 触发白名单行为与 `speech` 钩子定制 `FlavorReason` 台词（`Flavor` 台词不送 LLM）。
- **单向平台 + 按需双速跟踪**：窗口地形将可见顶层窗口顶边建模为单向平台，保持 `192×288` 整窗与 `WS_EX_TOPMOST`；在 1-hop 单跳底座上扩展为单屏 `MAX_PLATFORMS = 64` 固定容量 Dijkstra 连续多跳（默认 `MAX_JUMP_HOPS = 4`，调试上限 `6`），用精确保顶点钳制时长抛物线避免顶边裁剪与 `NaN`；空闲保持 3000ms 全量快照，仅在跟踪窗口非空时以 100ms 查询 `Platform::window_rect`，规避全局 `EVENT_OBJECT_LOCATIONCHANGE` 消息风暴。
- **US-9 躲窗后探头与穿行（R9d）**：采用保持 `TOPMOST` + `Canvas` 局部裁剪方案（`behavior/peek.rs`、`behavior/pass.rs` 与 `whisker-render/src/scene.rs` 裁剪），而非动态降 Z 序。
- **代价与后续演进**：暂不支持跨屏/无界全局寻路、侧壁攀爬与 mod 自定义帧级骨骼曲线；若未来需要数据化自定义动作，可在 `Pose` 参数层补充声明式曲线格式，不破坏既有 Event/Effect 契约。详见 `docs/ACTION_SYSTEM.md` 与 `docs/TERRAIN_AND_JUMP.md`。

## ADR-013 提醒系统拆分「规则」与「实例状态」，按轻量闹铃语义演进

背景：2026-12-18 Windows 实测与全链路排查发现，既有实现把三种调度语义与执行状态混在 `reminders.json` 的 5 个字段及纯内存集合中（`crates/whisker-core/src/mind.rs` 的 `once_done`、`last_fired`、`daily_fired` 与 `crates/voocat/src/profile.rs` 未保存的触发记录），导致单次提醒确认后重启必重弹、`Event::BubbleAck` 与提醒 ID 脱钩、周期/每日触发重启失准、退出未等待后台 `Worker` 落盘，以及大模型晚到改写复活已确认提醒或被普通发言/密码框捂眼吞没。

备选：（1）在既有 5 字段与内存集合上零散打补丁，仅把 `once_done` 塞进 `profile.json`；（2）引入 SQLite 与完整日程引擎（RRULE、农历、日历视图、ICS 同步）。前者无法解决多实例共享状态与三类提醒截然不同的错过策略，后者违背 ADR-005 且超出桌宠定位。

- **规则与实例状态分离**：将「规则」（`id`、`text`、调度模式、二期 `enabled` 开关）与「某一次到点触发的实例状态」（由唯一实例键或 `scheduled_at_ms` 标识，独立走 `pending → showing/queued → acked/skipped`）拆开。确认只消费该次实例，不误伤周期规则；未确认即退出时，下次仅补该未消费实例。
- **三类调度与错过策略（misfire）**：
  - **单次（`Once`）**：按绝对墙钟 `at_unix_ms` 触发；默认点击「知道了」才算完成并落盘 `to = "once:done"`，未确认前退出则下次启动补弹一次（已落地 `ONCE_CATCHUP_GRACE_MS = 7 天` 宽限上限：超期未确认且无有效稍后提醒时本会话静默跳过、不删除盘上记录，待 Windows 真机复测）；已完成条目默认保留 7 天后自动清理，防止长期占满 `MAX_REMINDERS = 200`。
  - **固定周期（`Interval`）**：按相对间隔 `every_ms` 与可选本地时段窗触发；错过不补账，确认后（或首次/重启缺失基线、系统时钟回拨 `last_fired_ms > now` 时）从当前时刻起算下一个间隔，不再缺省一开机即响。
  - **日历重复（`Daily` / 二期扩展 `Weekly`）**：按本地墙钟 `HH:MM` 与重复日判定（而非固定加 `86_400_000 ms`，避免跨时区与夏令时漂移）；在 `reminders.json` 持久化当日完成记录（如 `last_fired_day`）防同日重弹，跨天或超过宽限窗则跳过等待下一次。
- **向后兼容的存储与契约（ADR-005 / ADR-010）**：状态随共享的 `reminders.json` 落盘而非拆入各实例 `profile.json`，保持既有 5 字段数组与 `to = "once" | "once:done"` 向后兼容；一期通过可选字段（缺省省略，如 `last_fired_ms`、`last_fired_day`、`done_at_ms`，预留 `snooze_until_ms`）零迁移扩展，继续经 `reminders::update` 跨进程锁原子读写，保持 Lua mod `voocat.set_reminder` 与 `voocat.on("speech", ...)` 契约不变。
- **气泡确认绑定与防吞没**：常驻 `AckRequired` 提醒气泡绑定对应提醒 ID，运行时维护待确认队列（`pending_reminders`）。点击「知道了」仅确认当前 ID 并自动弹出下一条；`crates/voocat/src/runtime/driver/brain_io.rs` 的大模型晚到改写仅在该 ID 仍为当前活跃气泡时生效，失败回退不再以 `Passive` 覆盖 `AckRequired` 提醒；快捷聊天或 `crates/whisker-core/src/behavior/api.rs::stop_for_privacy` 捂眼打断时将未确认提醒暂存回队首，结束后恢复。
- **可靠落盘与多实例防重响（ADR-006）**：`crates/voocat/src/runtime/worker.rs` 持有后台线程句柄，退出前关闭任务通道并有界等待（约 2 秒）完成落盘；多实例复用既有 `USAGE_HUB_LOCK` 选举角色，默认仅由中枢实例触发提醒，并在提醒变更后通知其余在线实例重载，避免多猫齐响。
- **分期边界与代价**：一期（R13a，随 Batch 7 优先落地）完成上述持久化、队列防吞、退出等待落盘、7 天清理与多实例中枢触发；二期（R13b，排入 `docs/ROADMAP.md` 后续计划）补齐工作日/每周重复、`enabled` 开关、稍后提醒（Snooze）、大模型查看/取消提醒与单次绝对时间点、CLI 时区与动态展示标签统一，以及设置页输入校验提示与「清理已完成」按钮。明确不做复杂 RRULE、农历、日历视图、ICS 同步、多级提前提醒与参与者/地点字段。

# 文件索引

> 由 `cargo run -p xtask -- index` 从 `crates/` 下各 `.rs` 文件首行 `//!` 自动生成，**不要手改**。架构与硬红线见 `ARCHITECTURE.md`，常见改动入口见 `AGENTS.md` 任务路由。

<!-- index:start -->
| 文件 | 职责 | 行数 |
|---|---|---|
| **voocat** | | |
| crates/voocat/src/builtin.rs | 内置 mod：跟着 exe 一起发的默认内容。用户可以用同 id 的 mod 盖掉，也可以用 `voocat mod disable` 停掉。 | 31 |
| crates/voocat/src/cli.rs | 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。 | 656 |
| crates/voocat/src/commands/bench.rs | bench：headless 性能剖析与 24 小时模拟稳定性压测。 | 561 |
| crates/voocat/src/commands/control.rs | status、stop、shot、frame 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。 | 424 |
| crates/voocat/src/commands/instance.rs | `voocat instance list\|start\|stop`：列出已知与运行中的实例、拉起新猫或停止指定实例。 | 96 |
| crates/voocat/src/commands/llm.rs | llm：探活与看配置。chat：跟猫说一句话，回答出现在猫的气泡与日志里。 | 92 |
| crates/voocat/src/commands/mod.rs | 子命令实现。每个命令一个文件，对外只有 `run`。 | 26 |
| crates/voocat/src/commands/mod_switch.rs | mod 的停用与启用：在 mods 目录里放或拿走一个记号文件，再让运行中的实例重载。 | 64 |
| crates/voocat/src/commands/mods.rs | mod 命令：列出与重载运行中实例的 mod；不起实例也能检查一个 mod 目录，给 mod 作者用。 | 326 |
| crates/voocat/src/commands/pack/tests.rs | mod 导入导出命令的单元测试，覆盖并发锁、回滚、覆盖与通知归类。 | 429 |
| crates/voocat/src/commands/pack.rs | mod 包的导入与导出：把别人发来的 zip 装进 mods 目录，把装着的 mod 打成 zip 发给别人。 | 425 |
| crates/voocat/src/commands/reminder.rs | reminder：手动定时提醒的增删查。改完提醒正在跑的实例重读一遍，没在跑也不报错。 | 314 |
| crates/voocat/src/commands/render.rs | render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。 | 499 |
| crates/voocat/src/commands/selftest.rs | selftest：headless 自检，不建窗口。每项检查有名字、结果与细节，`--json` 给 AI 读。 | 150 |
| crates/voocat/src/commands/settings.rs | `voocat settings show\|set`：查看或修改音量、静音、开机自启与大模型配置，并通知运行中的实例热重载。 | 201 |
| crates/voocat/src/commands/usage.rs | usage：读某一天的使用记录并汇总。默认今天。没有记录的日子按零算，不报错。 | 157 |
| crates/voocat/src/crash.rs | 崩溃报告与启动自检清理：捕获未处理 panic 写脱敏报告，启动时清理过期日志、崩溃记录与孤儿临时文件。 | 441 |
| crates/voocat/src/instances.rs | 多实例管理：列出已知与运行中的猫、分配新编号、拉起新实例与通过控制管道停止实例。 | 177 |
| crates/voocat/src/llm_config.rs | 大模型配置：`<数据根>/config/llm.toml`。没写配置但环境里有 key 时按预设自动启用。 | 563 |
| crates/voocat/src/llm_fail.rs | 大模型失败时的基础回应：把错误归类成与开箱第四幕共用的猫的话，并控制播报频率与恢复提示。 | 386 |
| crates/voocat/src/main.rs | 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。 | 31 |
| crates/voocat/src/onboard.rs | 首次开箱的纯逻辑：名字校验、暗号校验、进度持久化、呼叫喵星结果归类与配置写盘。 | 525 |
| crates/voocat/src/pngutil.rs | PNG 输出。tiny-skia 的像素是预乘 alpha，写文件前要还原成普通 alpha，否则抗锯齿边缘发暗。 | 20 |
| crates/voocat/src/profile.rs | 实例档案：每个实例自己的数值、性格、位置与心思进度，存成 JSON。启动时读，运行中定期写。 | 301 |
| crates/voocat/src/reminders.rs | 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。 | 596 |
| crates/voocat/src/runtime/brain/tests.rs | 脑子的单元测试：记忆、同类只排一件、死了的工作线程、请求里带着什么、换下来的工具表、话的整理、聊天历史。 | 353 |
| crates/voocat/src/runtime/brain.rs | 脑子：把现状交给大模型，决定说什么、做什么，并把结果经 channel 交回主循环。 | 394 |
| crates/voocat/src/runtime/context.rs | 提示词：把猫的身份、现状与刚发生的事整理成给大模型的话。只做文字，不发请求。 | 495 |
| crates/voocat/src/runtime/control/parse.rs | 控制协议 JSON 行命令解析器，将请求文本反序列化为 `Control` 枚举。 | 283 |
| crates/voocat/src/runtime/control/tests.rs | 控制协议解析与分发的单元测试。 | 169 |
| crates/voocat/src/runtime/control.rs | 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。 | 542 |
| crates/voocat/src/runtime/driver/brain_io.rs | 运行时大模型回包处理、工具调用与后台工作线程轮询方法。 | 349 |
| crates/voocat/src/runtime/driver/layout.rs | 运行时显示器热插拔重排、档案读写与提醒重载驱动方法。 | 169 |
| crates/voocat/src/runtime/driver/onboard.rs | 运行时首次开箱输入窗轮询、提交与状态同步方法。 | 169 |
| crates/voocat/src/runtime/driver.rs | 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。 | 613 |
| crates/voocat/src/runtime/helpers.rs | 运行时辅助函数与 `App` 单轮步进、渲染和持久化收口方法。 | 267 |
| crates/voocat/src/runtime/mod.rs | 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。 | 642 |
| crates/voocat/src/runtime/mods.rs | mod 接线：把猫的现状递给 mod，把 mod 交出的意图翻成内核的 Event。 | 609 |
| crates/voocat/src/runtime/peers.rs | 同伴在场同步：把本实例的位置与朝向原子写入共享目录，并读取同机其他活着的猫。 | 268 |
| crates/voocat/src/runtime/sensors.rs | 感知接线：把平台的查询结果翻成内核事件。前台窗口、空闲时长、可见窗口快照都在这里。 | 240 |
| crates/voocat/src/runtime/status.rs | 状态查询：把实例此刻的样子拼成一份 JSON，`voocat status` 与排障都看它。 | 180 |
| crates/voocat/src/runtime/tests/brain.rs | 运行时里大模型这条线的测试：回话接上规则版的话、工具名单、请求失败时的表现、mod 改写的话怎么接上来。 | 657 |
| crates/voocat/src/runtime/tests/builtin.rs | 默认台词这部分的测试：内置 mod 接上后猫按原因说话，停掉它猫就只剩动作，用户能用自己的版本盖掉它。 | 497 |
| crates/voocat/src/runtime/tests/flavor.rs | 动作风味台词（`Reason::Flavor`）的集成测试：覆盖全部台词池、跳过大模型、守卫门控与副作用丢弃。 | 298 |
| crates/voocat/src/runtime/tests/llm_fail.rs | 大模型失败时的基础回应集成测试：按原因说话、配置错一次、临时错一小时一次、恢复报接通、聊天按同表说。 | 295 |
| crates/voocat/src/runtime/tests/loop_and_display.rs | 运行时主循环、拖拽、显示器重排与整窗合成的单元测试。 | 457 |
| crates/voocat/src/runtime/tests/mod_tools.rs | 运行时里 mod 这条线的测试里工具这部分：`sim-tool`、工具名、意图翻成内核事件、mod 读到的现状快照。助手在 `mods.rs`。 | 278 |
| crates/voocat/src/runtime/tests/mods.rs | 运行时里 mod 这条线的测试里钩子、装载、说话排队、`mod list` 与 `reload` 这部分。 | 561 |
| crates/voocat/src/runtime/tests/onboard.rs | 首次开箱运行时集成测试：用本地假 HTTP 服务与控制命令跑通五幕、错误表、续跑与重播。 | 304 |
| crates/voocat/src/runtime/tests/peers.rs | 多实例传感器中枢选举、故障接任与同伴发现的单元测试。 | 161 |
| crates/voocat/src/runtime/tests.rs | 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。 | 380 |
| crates/voocat/src/runtime/worker.rs | 后台线程：会等锁的小事与网络探活放到这里做，主循环不等。结果经 channel 回主循环，由它决定怎么收尾。 | 152 |
| crates/voocat/src/settings.rs | 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。 | 503 |
| crates/voocat/src/usage_log.rs | 使用记录的落盘与读回：按天一个 JSONL 文件，每行一个焦点时段。只有传感器中枢往里写。 | 326 |
| **whisker-core** | | |
| crates/whisker-core/src/anim.rs | 动画状态：呼吸、眨眼时间表、视线与朝向。走动、追逐这类动作在 behavior.rs，这里只管与行为无关的那一层。 | 311 |
| crates/whisker-core/src/apps/table.rs | 进程名到软件名与类目的规则表。只认路径最后一段，不分大小写。 | 472 |
| crates/whisker-core/src/apps.rs | 软件分类：可执行文件名与窗口标题到类目的规则表。只认进程名和标题关键词，不做猜测。 | 267 |
| crates/whisker-core/src/behavior/geom.rs | 行为层的平滑插值、步态周期、头部坐标、同伴距离与活动范围几何辅助函数。 | 184 |
| crates/whisker-core/src/behavior/micro.rs | 双槽位过程微动作运行时：精确竞争泊松采样、三段包络、通道互斥与槽位调度。 | 439 |
| crates/whisker-core/src/behavior/micro_poses.rs | 9 个内置过程微动作的姿态叠加曲线（所有旋转角单位均为度）。 | 175 |
| crates/whisker-core/src/behavior/micro_specs.rs | 9 个内置过程微动作的静态只读规格表（槽位分组、宿主掩码、通道与触发率）。 | 231 |
| crates/whisker-core/src/behavior/micro_tests.rs | 微动作运行时单元测试：帧率无关性（INV-A1）、通道互斥（INV-A5）、调制单调性（INV-A8）与数值健壮性（INV-A10）。 | 515 |
| crates/whisker-core/src/behavior/modulate.rs | 性格（`Personality`）与数值（`Needs`）对行为及微动作权重的温和调制函数。 | 127 |
| crates/whisker-core/src/behavior/physical.rs | 行为层的物理强制态（被拎起 `Held`、松手下落 `Drop`）入口与捂眼或密码框聚焦期间物理步进。 | 136 |
| crates/whisker-core/src/behavior/poses.rs | 行为状态机除发呆（`Idle`）外各行为的帧姿态合成。 | 440 |
| crates/whisker-core/src/behavior/select.rs | 行为层的同帧仲裁、待办请求消费、睡眠计划编排与加权自主调度。 | 467 |
| crates/whisker-core/src/behavior/spec.rs | 行为与动作的静态规格表、优先级、打断策略、身体通道位掩码与视线覆盖定义。 | 500 |
| crates/whisker-core/src/behavior/state.rs | 动作运行时状态：类型安全负载、定长动作计划、单槽待办请求与冷却账本。 | 462 |
| crates/whisker-core/src/behavior/step.rs | 行为状态机的状态进入、单拍推进（含下落物理）与同伴查找。 | 591 |
| crates/whisker-core/src/behavior/tests.rs | 行为层：决定猫此刻在做什么、往哪走、摆什么姿势的单元测试。 | 589 |
| crates/whisker-core/src/behavior/wander.rs | 自主散步频率配置、等待时长抽样与目标落点计算。 | 82 |
| crates/whisker-core/src/behavior.rs | 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。 | 582 |
| crates/whisker-core/src/effect.rs | 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。 | 56 |
| crates/whisker-core/src/event.rs | 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。 | 135 |
| crates/whisker-core/src/gaze.rs | 分段注视与输密码捂眼状态机：控制视线节奏、多目标权重、快速光标捕捉，以及密码框聚焦时的捂眼与偷瞄。 | 632 |
| crates/whisker-core/src/geom.rs | 几何：整数像素的点与矩形。内核与平台层共用的纯数据，坐标都是屏幕物理像素。 | 113 |
| crates/whisker-core/src/lib.rs | 引擎内核：事件/效果、几何、姿态、2D 骨骼、动画、行为、注视、开箱、数值、心思、感知、软件分类、世界状态机与基础约定。 | 36 |
| crates/whisker-core/src/logging.rs | 日志：JSON 行，同时写 stderr 与日志文件。带 target 字段，AI 用一条命令就能按模块过滤。 | 152 |
| crates/whisker-core/src/mind/tests.rs | 心思的单元测试：每条规则什么时候想说话、说的是哪一类、什么时候不说。 | 361 |
| crates/whisker-core/src/mind.rs | 心思：规则版的提醒与问候。看信号、时间与数值，决定要不要叫醒猫、想说哪一类话。 | 492 |
| crates/whisker-core/src/onboard/layout.rs | 首次开箱的纸箱落点、逃跑角落定位与三段式舔毛节律辅助函数。 | 115 |
| crates/whisker-core/src/onboard/pose.rs | 首次开箱各幕的猫体姿态合成与道具视觉状态计算。 | 338 |
| crates/whisker-core/src/onboard/tests.rs | 首次开箱五幕状态机的单元测试，覆盖流程流转、暂停、重播与跳过。 | 262 |
| crates/whisker-core/src/onboard/types.rs | 首次开箱五幕状态机的公开枚举、输入事件、视觉快照与步骤输出类型。 | 143 |
| crates/whisker-core/src/onboard.rs | 首次开箱五幕状态机：纯内核逻辑，无 OS 依赖，按单调时钟确定性推进。 | 578 |
| crates/whisker-core/src/paths.rs | 目录约定。环境变量 `VOOCAT_HOME` 可整体改道，测试与便携模式靠它。 | 153 |
| crates/whisker-core/src/perceive/tests.rs | 感知状态机：把传感器事件攒成“现在是什么情况”的单元测试。 | 477 |
| crates/whisker-core/src/perceive.rs | 感知状态机：把传感器事件攒成“现在是什么情况”。光标、输入活跃度、焦点时段、在场状态、电源。 | 539 |
| crates/whisker-core/src/pose.rs | Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。 | 306 |
| crates/whisker-core/src/rig/blender.rs | 2D 骨骼惯性融合混合器 `RigBlender` 与弹簧阻尼积分器。 | 529 |
| crates/whisker-core/src/rig/ik.rs | 2D 骨骼的 2-Bone 解析逆运动学（IK）、四肢与尾巴构建及几何插值辅助函数。 | 283 |
| crates/whisker-core/src/rig/tests.rs | 2D 骨骼 IK 与 `RigBlender` 弹簧融合的单元测试。 | 148 |
| crates/whisker-core/src/rig.rs | 2D 主动布娃娃骨骼系统（Active Ragdoll）与惯性融合混合器，含 2-Bone IK 四肢与弹簧过渡。 | 313 |
| crates/whisker-core/src/stats/tests.rs | 数值模型：七个变量按小时速率积分及互相牵制的单元测试。 | 130 |
| crates/whisker-core/src/stats.rs | 数值模型：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量，按小时速率积分，变量之间互相牵制。 | 576 |
| crates/whisker-core/src/time.rs | 时间约定：内核只认两种毫秒数，进程内单调时钟和墙钟。间隔与超时用前者，落盘和时间语义用后者。 | 169 |
| crates/whisker-core/src/usage.rs | 使用记录的汇总：把一天的焦点时段按类目与软件加总，给 status、提醒与认知识别用。 | 107 |
| crates/whisker-core/src/world/events.rs | `World::handle` 除节拍与光标外其余输入事件的分发处理。 | 351 |
| crates/whisker-core/src/world/helpers.rs | `World` 的开箱步骤应用、动作单调步进、落地与 `Flavor` 门控、朝向/注视/穿透同步、工作区选择与气泡裁剪辅助函数。 | 327 |
| crates/whisker-core/src/world/pose.rs | `World` 的帧率节拍调度、原始目标姿态与 2D 骨骼输出及只读状态访问器。 | 161 |
| crates/whisker-core/src/world/tests/action.rs | World 层动作系统不变量测试（单一步进、单调时钟与拖拽隐私）。 | 415 |
| crates/whisker-core/src/world/tests/action_flavor.rs | World 层动作风味台词（`Flavor`）门控、冷却与同拍仲裁测试。 | 395 |
| crates/whisker-core/src/world/tests/gaze.rs | World 里的分段注视与输密码捂眼测试：节奏、外部目标接口、转身解耦、捂眼停手偷瞄与不叫醒睡猫。 | 183 |
| crates/whisker-core/src/world/tests/mind.rs | World 里与心思有关的测试：午饭时段的回来、久坐提醒、睡觉时被叫醒、说话的截断。 | 434 |
| crates/whisker-core/src/world/tests/perception.rs | World 里与感知有关的测试：在场切换、离开回来、焦点时段、工作累计。 | 134 |
| crates/whisker-core/src/world/tests.rs | World：内核状态机的单元测试。 | 641 |
| crates/whisker-core/src/world.rs | World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。 | 512 |
| **whisker-llm** | | |
| crates/whisker-llm/src/client/tests.rs | HTTP 客户端的测试：一段段假流，加上本机回环上的假服务。都不碰外网。 | 474 |
| crates/whisker-llm/src/client.rs | HTTP 客户端：发请求，读流，把增量交给回调。阻塞式，放在工作线程上跑。 | 368 |
| crates/whisker-llm/src/lib.rs | 大模型接入：OpenAI 兼容的 chat/completions，流式，带工具调用。预设 DeepSeek 与 GLM 两家。 | 11 |
| crates/whisker-llm/src/message.rs | 对话消息与工具定义。字段名与 OpenAI 的格式一致，序列化后直接进请求体。 | 167 |
| crates/whisker-llm/src/provider.rs | 服务商预设与配置。统一按 OpenAI 兼容格式说话，差别只在地址、模型与几个开关。 | 216 |
| crates/whisker-llm/src/sse.rs | SSE 流的解析：把一行行 `data:` 攒成文字、推理与工具调用。 | 241 |
| **whisker-mod** | | |
| crates/whisker-mod/src/api.rs | 宿主接口：mod 眼里的 `voocat` 表，登记类仅在 init.lua 有效，动作类逐个查权限。 | 464 |
| crates/whisker-mod/src/assets.rs | 素材：mod 读自己目录里的文件。名字只能是文件名，不许带路径，大小有上限。 | 131 |
| crates/whisker-mod/src/error.rs | mod 侧的错误：哪个 mod、出了什么事。装不上与跑出错分开，前者整个 mod 不加载。 | 60 |
| crates/whisker-mod/src/host/bundled.rs | 内置 mod 的测试：从编进程序的文本里装、盘上的同 id 目录压过它、记号文件停用、个数上限留位子。 | 167 |
| crates/whisker-mod/src/host/cases.rs | 宿主的测试：装 mod、调工具、钩子改话、定时器、跑飞与越权被拦。 | 597 |
| crates/whisker-mod/src/host/gates.rs | 宿主的测试：登记数到上限就拒、mod 停用后说清楚、`mod check` 只装目标、隐藏目录不算 mod、`voocat.look` 是登记类的。 | 445 |
| crates/whisker-mod/src/host/load.rs | 装 mod：从 mods 目录与编进程序的内置清单读清单与入口脚本，管停用记号与个数上限。`voocat mod check` 也在这里。 | 400 |
| crates/whisker-mod/src/host/tools.rs | 宿主的工具与信号钩子的测试：名字与参数的规矩、停用后的报错、信号钩子收到的字段。 | 169 |
| crates/whisker-mod/src/host.rs | 宿主：管 mod 的沙箱与登记结果，把工具调用、钩子、定时器派进去，把意图收出来。 | 435 |
| crates/whisker-mod/src/intent.rs | 意图：mod 想让猫做的事。运行时把它们翻成内核的 Event，mod 自己碰不到内核。 | 44 |
| crates/whisker-mod/src/lib.rs | mod 宿主：在隔离的 Lua 沙箱中加载 `mod.toml` 与 `init.lua` 并收集意图。 | 27 |
| crates/whisker-mod/src/manifest.rs | `mod.toml`：一个 mod 的身份、权限与预算。字段写错、id 不合规都在这里拦下。 | 313 |
| crates/whisker-mod/src/pack/tests.rs | mod 包的测试：打包与解包来回、别处做的 zip 也认、危险的路径与超限都被拦下，而且拦下时盘上不留东西。 | 639 |
| crates/whisker-mod/src/pack.rs | mod 包：一个 mod 目录打成 zip，或者把 zip 解开成文件。 | 695 |
| crates/whisker-mod/src/pattern/cases.rs | 模式匹配的测试：与 Lua 自带的 C 实现逐例对照返回值与报错，另验步数上限把病态模式截住。 | 356 |
| crates/whisker-mod/src/pattern.rs | Lua 模式匹配的 Rust 实现，带步数上限以防病态回溯卡死主循环。 | 539 |
| crates/whisker-mod/src/pattern_fns.rs | 模式函数：为 Lua 暴露 `string.find`、`match`、`gmatch`、`gsub` 兼容封装。 | 465 |
| crates/whisker-mod/src/sandbox/cases.rs | 沙箱的测试：读盘的函数不在、`__gc` 挂不上、`pcall` 循环绕不过预算、墙钟拦得住 C 函数循环、表转 JSON 的边界。 | 362 |
| crates/whisker-mod/src/sandbox.rs | Lua 沙箱：白名单标准库、指令预算、墙钟上限。一个 mod 一个实例，全局表互相看不见。 | 388 |
| crates/whisker-mod/src/testkit.rs | 测试公用的东西：带进程号与自增序号的临时 mods 目录、往里写 mod 与起宿主的助手、模式匹配的原味对照。 | 132 |
| crates/whisker-mod/src/tool.rs | 工具：mod 登记给大模型用的能力。清单进大模型的工具表，调用回到 mod 的回调。 | 89 |
| **whisker-platform** | | |
| crates/whisker-platform/src/debug.rs | 原生实时数值调试窗口的数据快照。内核与运行时只把纯数据交出去，平台层负责展示。 | 32 |
| crates/whisker-platform/src/framing.rs | 控制通道成帧与超时约定：一行 JSON 请求换一行 JSON 回复，行尾是 `\n`。 | 220 |
| crates/whisker-platform/src/headless.rs | Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。 | 111 |
| crates/whisker-platform/src/info.rs | 平台查到的事实：会话、内存、显示器、前台窗口、可见窗口快照、会话事件、感知器报告。 | 161 |
| crates/whisker-platform/src/lib.rs | 平台抽象：内核、运行时与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。 | 10 |
| crates/whisker-platform/src/onboard.rs | 首次开箱的平台交互窗抽象：第三幕取名输入框、第四幕呼叫喵星表单，不碰 OS 类型。 | 65 |
| crates/whisker-platform/src/platform.rs | Platform trait。内核与运行时只通过它拿事实、下命令，拿到的都是纯数据，失败走 io::Error。 | 121 |
| crates/whisker-platform/src/settings.rs | 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。 | 88 |
| crates/whisker-platform/src/surface.rs | Surface：宠物窗口的抽象。运行时只认这个 trait，Windows 与 macOS 各自实现。 | 96 |
| **whisker-platform-win** | | |
| crates/whisker-platform-win/src/autostart.rs | 开机自启：写入或删除当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\VooCat`。 | 132 |
| crates/whisker-platform-win/src/capture.rs | 屏幕截取：把屏幕上一块矩形抓成 Frame。会话没有连接显示设备时整屏抓取会失败，比如 RDP 断开后的会话。 | 118 |
| crates/whisker-platform-win/src/debug_window.rs | 原生 Win32 实时数值调试窗口：双缓冲 GDI 零闪烁展示猫的七项数值、体重、性格与实时状态。 | 587 |
| crates/whisker-platform-win/src/desktop.rs | 可见顶层窗口的快照：矩形、标题、所属程序、是否最小化。给“躲到窗口后面探头”“沿窗口边走”这类行为用。 | 75 |
| crates/whisker-platform-win/src/focus.rs | 前台窗口：谁在前台、属于哪个进程、标题是什么。用 WinEvent 钩子等切换事件，不轮询。 | 243 |
| crates/whisker-platform-win/src/hooks.rs | 全局输入钩子：低级鼠标与键盘。只统计活动量，不记键码也不记内容。 | 115 |
| crates/whisker-platform-win/src/idle.rs | 用户空闲时长：系统报告的距上一次键鼠输入过了多久。 | 21 |
| crates/whisker-platform-win/src/input.rs | 鼠标的原始输入查询：光标位置与左键状态。全局键鼠活动在 `hooks`，空闲时长在 `idle`。 | 23 |
| crates/whisker-platform-win/src/lib.rs | Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。 | 207 |
| crates/whisker-platform-win/src/locks.rs | 命名互斥量：多个实例之间抢“唯一写者”这类角色。拿到的人独占，进程退出时系统自动释放。 | 50 |
| crates/whisker-platform-win/src/memory.rs | 进程内存占用。给 status 与 selftest 报数，判断“内存占用低”靠它。 | 31 |
| crates/whisker-platform-win/src/monitors.rs | 显示器：边界、工作区、哪块是主屏。坐标是物理像素，前提是进程已声明按显示器 DPI 感知。 | 54 |
| crates/whisker-platform-win/src/onboard_input/controls.rs | 首次开箱输入浮窗的 Win32 控件构建、文本读写与命令回调辅助函数。 | 201 |
| crates/whisker-platform-win/src/onboard_input.rs | 首次开箱的原生 Win32 可聚焦输入浮窗：第三幕鱼形铭牌取名条、第四幕呼叫喵星表单。 | 460 |
| crates/whisker-platform-win/src/pipe.rs | 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。 | 393 |
| crates/whisker-platform-win/src/platform.rs | WinPlatform：把会话、内存、时区、显示器、光标拼起来交给 Platform trait。 | 141 |
| crates/whisker-platform-win/src/security.rs | 管道的安全描述符：只许本用户、SYSTEM 与管理员连上来。 | 120 |
| crates/whisker-platform-win/src/session.rs | 会话与权限：进程在哪个会话、是否在交互桌面、是否提权。SSH 会话里 interactive 为 false。 | 75 |
| crates/whisker-platform-win/src/settings_dialog/handlers.rs | 原生 Win32 设置面板的控件创建、消息分发与提醒/实例操作辅助函数。 | 197 |
| crates/whisker-platform-win/src/settings_dialog.rs | 原生 Win32 设置面板：不嵌 WebView、不开端口，管理大模型、音量、开机自启、定时提醒与多实例。 | 622 |
| crates/whisker-platform-win/src/timezone.rs | 本地时区：按给定墙钟时刻算偏移，夏令时交给系统，不自己维护时区表。 | 48 |
| crates/whisker-platform-win/src/tray.rs | 系统托盘图标：挂在宠物窗口句柄上，右键弹托盘菜单、双击开设置，资源管理器重启后自动补挂。 | 142 |
| crates/whisker-platform-win/src/window/surface.rs | 宠物窗口的 Win32 窗口类注册、DIB 位图创建与 `Surface` trait 实现。 | 114 |
| crates/whisker-platform-win/src/window.rs | 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。 | 668 |
| **whisker-render** | | |
| crates/whisker-render/src/bubble.rs | 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。 | 127 |
| crates/whisker-render/src/canvas.rs | Canvas：tiny-skia 的薄封装。统一线型、路径构造与裁剪，画法代码只管形状与颜色。 | 486 |
| crates/whisker-render/src/cat/body.rs | 默认猫的躯干包络、关节四肢、肉垫与四节点尾巴绘制。 | 431 |
| crates/whisker-render/src/cat/fx.rs | 默认猫的地面扬尘、炸毛、奔跑特效、项圈、猫窝与键盘道具绘制。 | 195 |
| crates/whisker-render/src/cat/head.rs | 默认猫的头部轮廓、双耳、捂眼肉垫、睡着符号与面部表情绘制。 | 447 |
| crates/whisker-render/src/cat/tests.rs | 默认猫画法的单元测试。 | 335 |
| crates/whisker-render/src/cat/turn.rs | 连续 2.5D 错峰转身渲染：在头/躯干/尾偏航过渡期间以正面饱满轮廓衔接左右镜像稳态，避免过零瞬切。 | 585 |
| crates/whisker-render/src/cat.rs | 默认猫的程序化骨骼画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。 | 309 |
| crates/whisker-render/src/frame.rs | Frame：一块预乘 alpha 的 RGBA 像素，内核与平台层之间搬运画面的唯一格式。 | 157 |
| crates/whisker-render/src/lib.rs | 渲染：把姿态与文字画成预乘 RGBA 像素。纯计算，不碰 OS，headless 与各平台共用。 | 10 |
| crates/whisker-render/src/look.rs | 配色包：把 mod 用 `voocat.look` 交来的一张表合进猫的配色。 | 270 |
| crates/whisker-render/src/props/tests.rs | 开箱道具画法的单元测试，覆盖包裹、铭牌、罐头电话与信号波纹。 | 199 |
| crates/whisker-render/src/props.rs | 开箱道具的画法：包裹、铭牌、罐头电话、信号波纹。 | 583 |
| crates/whisker-render/src/scene.rs | 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。 | 395 |
| crates/whisker-render/src/text.rs | 文字：用系统字体把一段话排成行再栅格化。逐字符排版，中文够用，不做连写与复杂断词。 | 545 |
| **xtask** | | |
| crates/xtask/src/main.rs | 仓库工具：生成并校验 docs/FILE_INDEX.md 的文件索引，并检查首行职责完整性与超长文件提醒。 | 214 |
<!-- index:end -->

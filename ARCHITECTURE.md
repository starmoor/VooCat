# 架构

> 给 AI 和新读者的地图：先用 `AGENTS.md` 任务路由定位，再按需跳读下方章节。完整源文件索引见 `docs/FILE_INDEX.md`（由 `cargo run -p xtask -- index` 生成，别手改表格）。
>
> **章节速查**：§1 分层与所有权 · §2 时间与帧率 · §3 控制协议 · §4 感知 · §5 行为/骨骼/数值 · §6 心思与档案 · §7 大模型 · §8 mod · §9 构建部署 · §10 硬红线与暗坑 · §11 文件索引（见 `docs/FILE_INDEX.md`）

## 1. 分层与数据边界

内核是单线程确定性状态机，数据单向流动：

```
窗口消息 / 节拍 / 控制通道 ──Event──▶ whisker-core 的 World ──Effect──▶ 运行时执行
                                              ▲     │
                                    mod 与大模型也走同一对 Event / Effect
```

| 层 | crate | 能依赖 | 不能做 |
|---|---|---|---|
| 内核 | whisker-core | 无（零外部依赖；仅 `logging`/`paths`/`time` 三个受限基础设施模块使用 `std::fs`/`std::time`） | 碰业务文件读写、网络、窗口。`Pose` 与 `RigPose` 放这里，是内核算出来的状态 |
| 渲染 | whisker-render | core | 碰 OS，决定什么时候画 |
| 契约 | whisker-platform | core、render | 出现任何 OS 类型。`Surface`（含窗口、输入与设置/调试/开箱原生 UI 入口）、`ControlListener` 与只读 `capabilities`（`OsFamily`/`BackdropTier`/`DpiTier`/`PlatformCapabilities`/`Platform::capabilities()`）是运行时认得的全部平台能力；同时承接纯逻辑下沉模块 `settings/{normalize.rs, reminders.rs}`、`pet_profile::validate_profile_patch` 与 `sticky_notes::StickyNotesSession` |
| 平台层 | whisker-platform-win | platform、render、core、windows crate | 写业务判断，只翻译事实与执行效果。经 `compat.rs` 统一管理高版本 Win32/NT 符号动态加载与 Win7+ 降级，`WinPlatform::capabilities()` 已接线 |
| 产品 | voocat | 以上全部 | 把业务写进命令文件。主循环在 `runtime` |
| 大模型 | whisker-llm | 无内部 crate（`ureq`、`serde`、`serde_json`） | 碰 OS、碰内核。唯一调用方是 `voocat/src/runtime/brain.rs`，见第 7 节 |
| mod | whisker-mod | 无内部 crate（`mlua`、`serde`、`serde_json`、`toml`、`flate2`） | 碰 OS、碰内核。mod 只能交意图，唯一调用方是 `voocat/src/runtime/mods.rs`，见第 8 节 |

运行时主循环在 `voocat/src/runtime`（入口 `mod.rs`，启动引导 `init.rs`），每一轮做三件事：

1. `surface.pump` 等窗口消息，超时值取自内核的 `ms_until_wake`。
2. 把控制请求、窗口事件、节拍依次翻成 Event 喂给 `World`。
3. 逐个执行 Effect：挪窗、切穿透、抓鼠标、渲染上屏、弹菜单、把说话意图先问 mod 再转给大模型、退出。

一拍喂完之后把心思看过的信号取出来转给订阅了的 mod，再看 mod 的定时器到没到点，最后把排队的 mod 的话放出来，见第 8 节。

每轮处理完控制请求先 `poll_brain` 取回大模型已经到了的回复，再收窗口事件、喂节拍。主循环从不为网络等待，回复怎么回来见第 7 节。

数据所有权：

- 位置、穿透状态、动画状态归 `World`，只有主线程能改。
- 最近一帧的像素归运行时，命中测试用它。
- 控制通道的线程只做转发。回复由主循环生成，管道线程最多等 4 秒（已认领请求另给 500 毫秒宽限）。
- 会等锁或耗时的事交后台线程做（`runtime/worker.rs`），目前包含加提醒与开箱第四幕大模型探活。结果经 channel 回主循环收尾，主循环上没有会等上一秒以上的调用。
- 跨实例的数据归共享目录，传感器中枢是唯一写者。
- 大模型 key 只存全局配置，实例档案里不存。
- mod 的 Lua 状态归 `ModHost`，只有主线程进得去。mod 读到的现状是进回调之前刷的一份快照，回调里拿不到内核，只能交意图。

## 2. 时间与帧率

- `MonoMs`：进程内单调毫秒，只用于间隔与超时。
- `UnixMs`：墙钟毫秒，用于落盘与时间语义。内核的墙钟由启动时刻加单调流逝推算，系统时间被回拨也不会倒流。
- 本地日与本地时刻由 `local_parts(unix, offset)` 算，偏移由平台层按时刻给出，内核不算时区。
- 帧率不固定。`World::ms_until_wake` 给出下一次醒来的时间：动作、拖拽、坠落、落地特效、骨架回弹、开箱与眨眼约 60 帧（16 ms），醒着待机约 30 帧（33 ms），深睡约 12 帧（83 ms）；光标距窗口 96 像素内每 16 毫秒轮询一次，远离时每 80 毫秒。

## 3. 控制协议

- 命名管道 `\\.\pipe\voocat-<id>`，一行 JSON 请求换一行 JSON 回复。第一个建出管道的实例独占这个 id，所以同 id 只能起一个实例。
- 正式管道命令有 status、stop、shot、frame、dump-terrain、chat、pomodoro、reload-reminders、snooze-reminder、reload-settings、mod-list、mod-reload、peer-ping。命令行还有 run、say、pomodoro start|pause|resume|skip|stop|status、reminder list|add|remove|enable|disable|prune、settings show|set、instance list|start|stop、llm ping、mod init|schema|list|reload|check|import|export|disable|enable|remove、usage、doctor、replay、render、bench、selftest、version 与 help。管道上的命令定义在 `runtime/control.rs`（解析在 `control/parse.rs`，截屏与抓帧在 `control/capture.rs`），独立命令在 `commands/` 下。
- 测试命令都以 `sim-` 开头，往运行时注入事件：sim-cursor、sim-drag、sim-release、sim-micro、sim-focus、sim-idle、sim-session、sim-clock、sim-password、sim-windows、sim-jump、sim-say、sim-action、sim-onboard、sim-text、sim-call。sim-tool 调一个工具，走大模型调工具的同一条路。命令行帮助里有每个的参数。事件回放测试也从这里进。
- 猫说了什么、换了什么行为、调了什么工具都记进实例日志，target 依次是 `say`、`behavior`、`tool`；大模型没回话的原因 target 是 `llm`。气泡只停几秒，轮询状态看不到，复盘要看日志。
- 从 SSH 的 session 0 可以直接连交互会话里实例的管道。

## 4. 感知

感知分两半：平台层采集事实，内核的 `Perception` 攒成现状。

| 事实 | 来源 | 进内核的事件 |
|---|---|---|
| 鼠标移动、点击、滚轮 | 低级鼠标钩子，移动只留最新一处 | `Mouse` |
| 按键，不带键码 | 低级键盘钩子 | `Key` |
| 前台窗口 | WinEvent 钩子报变化，主循环再查进程、标题与外框矩形 | `Focus` |
| 密码框焦点 | 后台 MTA 线程用 UI Automation 只读 `IsPassword` 属性，不读内容 | `PasswordFocus` |
| 空闲时长 | 每拍问一次系统 | `Observe` |
| 锁屏、解锁、远程连接与断开、睡眠与唤醒 | 窗口消息 | `Lifecycle` |
| 可见窗口快照（慢通道） | 每 3 秒或前台/复核脏标记时按 Z 序（`GetTopWindow`/`GW_HWNDNEXT`）枚举，位于 `PasswordFocus` 之后、`Observe` 之前 | `Windows` |
| 跟踪窗口瞬时矩形（快通道） | 仅在 `tracked_window()` 非空时每 100 毫秒单窗查询，位于 `PasswordFocus` 之后、`Observe` 之前 | `WindowTracked` |

- 光标速度拿相隔 8 毫秒到 1 秒的两次采样算。高轮询率的鼠标两拍总在 8 毫秒以内，挨得近的采样先攒着凑够再量，不然速度恒为零，猫永远不盯不追。
- `Perception` 给出在场状态、活跃度、光标速度、当前焦点、连续工作分钟数。在场状态有活跃、发呆、离开、锁屏、远程断开五种，5 分钟没输入算发呆，15 分钟算离开，锁屏与远程断开优先于空闲时长。
- 值得反应的事以 `Signal` 攒在内核里：在场变化、离开后回来、前台类目变化、连续工作满 25 分钟。心思在节拍里先读，`World::take_signals` 只取走心思已经看过的那一段，免得越攒越多。
- 焦点时段短于 2 秒的来回切换并进前一段，不单独成段。定稿的时段变成 `Effect::RecordUsage`。
- 主人离开、锁屏或远程断开后焦点时段结束，这段时间不记到任何窗口上，也不计连续工作。所以断开的会话里要先 `sim-idle --ms 0` 再 `sim-focus`。
- 使用记录由抢到命名锁 `Local\VooCat-UsageWriter` 的实例写进 `shared/usage/usage-日期.jsonl`，保留 90 天。窗口标题会落盘，只留在本机。
- 软件分类是规则表，在 `whisker-core/src/apps.rs`。进程名定大类，浏览器再看标题细分到视频、阅读、聊天。

## 5. 行为与数值

行为层在内核里，`whisker-core/src/behavior.rs` 及其子模块（`types`、`spec`、`state`、`select`、`modulate`、`enter`、`step`、`gaze`、`physical`、`drop`、`jump`、`jump_exec`、`jump_arc`、`obstacle`、`pass`、`peek`、`poses`、`micro`、`micro_specs`、`micro_poses`、`wander`、`weights`、`geom`），窗口地形管线位于 `whisker-core/src/terrain.rs`（含 `terrain/{types,arc,obstacle,path,query}.rs`）。输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态、视线覆写和风味台词提示（`Flavor`）。

- 行为有睡（`Sleep`）、发呆（`Idle`）、走动（`Walk`）、盯着鼠标（`Watch`）、追鼠标（`ChaseCursor`）、追同伴（`ChasePeer`）、扑（`Pounce`）、敲键盘（`Type`）、伸懒腰（`Stretch`）、打招呼（`Greet`）、蹭蹭（`Nuzzle`）、被拎起（`Held`）、下落（`Drop`）、跳跃（`Jump`）、理毛（`Groom`）、打哈欠（`Yawn`）、窗后探头（`Peek`）、踩奶（`Knead`），共 18 种。累了或醒够随机预算就回窝，猫没耐心。一觉最多睡 6 到 12 分钟。话还挂在头上的时候不起回窝的念头，累坏的猫被叫醒后不会第二拍又睡着。
- 双槽位过程微动作在 `MicroRunner`（`behavior/micro.rs`、`micro_specs.rs`、`micro_poses.rs`）：`detail_slot` 与 `expressive_slot` 通道互斥，内置 27 个微动作（`scruff_struggle`、`held_curl`、`ear_twitch`、`sneeze`、`stumble`、`tail_glance`、`dream_kick`、`keyboard_mash`、`groom_pause`、`ledge_dangle`、`head_tilt`、`slow_blink`、`paw_shake`、`ear_flatten`、`tail_wrap`、`nose_lick`、`back_ripple`、`loaf_tuck`、`whisker_splay`、`chirp_chatter`、`cheek_rub`、`tail_tip_flick`、`ear_swivel`、`paw_tuck_shift`、`chin_stretch`、`nose_twitch`、`shoulder_roll`），采用帧率无关的泊松竞争公式 `-expm1(-Λ*dt)` 并受 `Personality` 与 `Needs` 调制。
- 动作风味台词（`Reason::Flavor`）经 `SpeechGate` 与运行时 `driver.rs::can_show_flavor` 门控（不顶掉气泡、不唤醒睡猫、捂眼/密码框焦点/开箱/全屏低打扰下抑制），对应 `FlavorReason` 的 11 组风味台词池（含 `dizzy`）位于内置 mod `default-lines`（该 mod 共 32 组 / 98 条：`lines` 21 组含 11 组风味与 10 组日常、`phase_lines` 5 组、`reactions` 6 组），跳过大模型、不套用 5 秒改写最小时长，并丢弃钩子返回的全部副作用意图。
- 窗口地形、连续多跳与窗后互动（R9c/R9d，见 `docs/TERRAIN_AND_JUMP.md`）：仅将当前工作区内可见顶层窗口的上边缘建模为单向平台（自顶向下水平区间减法去遮挡、`WorkFloor` 恒保留），支持最多 4 跳（调试面板上限 6 跳）精确抛物线 `Jump` 与拖放连续防隧穿 `Drop` 吸附、地面防穿窗与绕行、窗后探头 `Peek` 与不可跳高窗的窗后穿行（`behavior/pass.rs` + `Canvas` 局部裁剪）；双速随窗跟踪（慢通道 3 秒重建、快通道 100 毫秒单窗查询，窗后穿行态 50 毫秒）配合 `pid` 校验、400 逻辑像素瞬移护栏与 240 毫秒/2 次失撑宽限，并由 `settings.window_terrain`（默认 `true`）、`settings.do_not_disturb`（默认 `false`，锚定地面空白区）与 `settings.gaze_mode`（默认 `action`）控制。
- 地面线与夹取按窗口所在的那块屏算，`World::area` 给出它；所有屏工作区的并集只是拖动时的活动范围。各屏高度不同时按并集算，猫在矮屏上游走会走到屏幕下沿外面。窗口换了屏，窝搬到新屏的右下角。
- 菜单与外部动作带着发生的时刻进内核。菜单开着的时候不走节拍，拿上一拍的时刻当现在，气泡的截止时刻会落在菜单打开之前。
- 光标互动门控（`anim.rs`、`behavior.rs`）：光标进入头部 220 逻辑像素（`INTERACT_RANGE`）且停留满 1200 毫秒（`INTERACT_DWELL_MS`）后，若速度超过 140 逻辑像素/秒才开始涨兴趣；离开互动区后停留计时以 3 倍速衰减。兴趣过四分之一先盯着看，涨满就追，追到了扑一下；追 7 秒没追上就算了。
- 追超时或扑过一下之后兴趣清零，一次捕猎到此为止。
- 主人连续活跃 6 秒以上，猫掏出小键盘跟着敲 14 秒，然后歇 90 秒。
- 自主散步由 `WanderFrequency`（`behavior/wander.rs`）控制：`Off`（原地不走）、默认 `Rare`（45–90 秒、±160 逻辑像素）与 `Normal`（9–16 秒、±260 逻辑像素）。
- 只有发呆与盯着看时猫跟着光标转身（越过 36 逻辑像素中心死区 `TURN_GATE_PX`、停留满 1200 毫秒，转身冷却 1500 毫秒 `TURN_COOLDOWN_MS`）。其余行为保持进入时的朝向，内核让动画层与行为层的朝向一致。转身通过 `RigBlender` 的 2.5D 错峰弹簧完成（`head_yaw` 17.0 / `facing_scale` 12.5 / `tail_yaw` 8.5，配合 `gaze_screen_x`），而非原地硬镜像。
- 视线与输密码捂眼在 `whisker-core/src/gaze.rs`（含 `gaze/{action,cover}.rs`）：默认 `GazeMode::Action` 优先跟随 `action_gaze_hint` 与近距滞回（静止 3.8 秒厌倦），保留 `Cursor` 模式分段注视与快移吸附，同时提供 `World::look_at` 给开箱铭牌与多猫互动；密码框聚焦时停活动、捂眼、安静、暂停注视与敲键盘，失焦后先从爪缝偷瞄再放爪，不叫醒睡着的猫。
- 数值在 `stats.rs`：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量按小时速率积分，变量之间线性牵制，睡觉用另一组速率。积分内部切成不超过 5 分钟的小步，补算几小时与逐帧推进结果一致。基因系数让每只猫节奏不同。
- 生物共振引擎（Wave 3 Phase 0–2，位于 `whisker-core/src/stats/{profile,food,tuning,stomach,metabolic,social,capability,bonding,habits,circadian}.rs` 与 `world/{bio_engine,bio_lifecycle,bio_phase2}.rs`）：
  - **先天与稳态（L0）**：`CatProfile` 汇总品种、性别、代谢稳态与基因系数，驱动基础代谢（BMR）与骨架体重缩放。
  - **胃容积与非对称代谢（L1/L3）**：`StomachState` 执行主食胃满与零食犯腻防刷分门控并按清/睡双速率消化排空；`MetabolicTracker` 维护 `±25 kcal` 糖原死区能量结余池、非对称囤脂/燃脂与运动增肌分流，以及 24h 滑动体脂安全上限；`world/bio_lifecycle.rs` 提供 4 档平滑离线追赶与在线自主喝水/觅食兜底。
  - **社交电量、信任与习得（L2/L4）**：`SocialBattery` 实现 `<=0.20` 过刺激进入 / `>=0.55` 解除的迟滞状态机；`TrustState` 维护带单日封顶、冷却与离线双保底的长期信任曲线及露肚皮渐进解锁边界；`PlayHabits` 为 5 类日常玩法维护 `[0.60, 1.80]` 有界 EMA 亲和度与均值回归；`CircadianTracker` 按循环均值慢速 EMA 给出 `[-2.5, +2.5]h` 主人作息相位微偏；`CapabilityView` 汇总全部生理与气质派生为唯一只读出口。`behavior/weights.rs` 已解锁 `USE_FIXED_DEV_WEIGHTS = false` 启用真实性格与生理权重调制（保留 `DebugOverrides.use_fixed_action_weights` 调试切换）。
  - **T6 仅内存调试与审计流**：`whisker-platform::bio_debug`、`voocat/src/runtime/driver/debug/{bio,bio_panel}.rs` 与 `runtime/control/bio_debug.rs` 提供四分区生理调试快照、状态直写、时间快进与仅内存 `BioTuning` 覆盖/一键恢复默认（直连真实 `World`，严禁写入 `profile.json` 或 `settings.toml`），并经有界 `BioAuditRing` 采集内核与调试发出的 `target="bio"` 审计日志（Win32 面板实机交互待 Windows 真机复测）。
- 姿态在 `pose.rs`：站、坐、趴三种形态，腿、尾、耳、视线、前爪、道具、情绪、项圈与特效强度都是参数。动画层给呼吸、眨眼、视线，行为层改动作部分。
- 骨骼在 `rig.rs`：`RigPose` 与 `RigBlender` 把 `Pose` 映射为 2D 主动布娃娃骨骼（2-Bone 解析 IK 四肢、四节点尾巴与弹簧惯性混合），渲染管线按 `Pose -> RigPose -> cat::draw_rig_at` 绘制。
- 拖拽与下落归行为层 `Held`/`Drop`（入口在 `behavior/physical.rs`，重力积分、单向窗顶吸附与缓冲推进在 `behavior/drop.rs`）：左键拖动进入 `Held`，松手进入 `Drop` 受重力下落并执行连续单向扫描（可落在可见窗顶或当前屏 `floor_y`，起落 `foot.y` 相对平台 `[-4, +2] * scale`（四舍五入）时直接贴合），触地后进入 180 毫秒压扁缓冲；`World::landing_fx_ms` 按落面分流（地面 950 毫秒临时地面淡出与前 420 毫秒扬尘，窗顶 340 毫秒冷灰细接触影线与窗缘高光）。
- 说话用 `World::say`，`ms` 毫秒后自己收起，超过 48 字截掉加省略号。睡着时先坐起来再说；大模型隔几秒才接话，那时猫可能已经回窝。
- 渲染时窗口上方 96 逻辑像素放气泡，下方 192 是猫。气泡过高会缩字号，最矮字号还放不下就顶着窗口上沿，宁可盖住猫。
- 设计文档：统一动作系统、拎颈拖拽与 `MicroAction` 框架见 `docs/ACTION_SYSTEM.md`（R9b 已实现）；跳跃、窗口地形与窗后探头/穿行见 `docs/TERRAIN_AND_JUMP.md`（R9c 已实现，R9d 推进中）。

## 6. 心思、提醒与档案

规则版的心思在内核 `whisker-core/src/mind.rs`：按规则决定什么时候想说话、想说的是哪一类，把说话意图交出去。话不在内核里，由 mod 的 speech 钩子给，默认台词是内置 mod，见第 8 节。配了大模型时由它接着发挥，见第 7 节。

- 看的是信号、本地时间与数值。最多一拍说一句，两句没人问的话之间至少隔 45 秒。猫自己饿了渴了找人不受这个间隔限制，但自己每 10 分钟才喊一次。
- 喝水每 55 分钟一次，说话时猫自己也喝一口。存档里的喝水时刻落在未来就当没记过，从现在起算，两次启动之间系统时间被回拨过时不至于哑掉。连续工作满 50 分钟提醒起来走走，猫同时伸懒腰。手动提醒按各自的间隔与时间窗。
- 只有主人在时才按时间提醒。提醒到了会把睡着的猫叫醒。
- 解锁与远程连接等于回来。走的时刻是最后一次输入、锁屏或远程断开里最早的那个边界：人已经不在时又锁屏或断开，沿用更早的时刻，中间人没有回来过。离开不到一分钟不打招呼。午饭与晚饭时段回来问吃了什么，出去三小时以上说好久不见。
- 早上好一天一次，只在 5 点到 11 点说，排在喝水提醒前面。电脑重启与睡眠唤醒都有信号，睡眠唤醒超过半小时才提一句。
- 内核右键菜单定义在 `world.rs` 的 `MENU_ITEMS`（共 9 项：前 5 项为 `MENU_ACTIONS`，即摸摸头、喂食、喂水、玩一会儿、给零食，改数值并让猫说一句开心话；后 4 项为 `MENU_*` 常量，即调试面板、再看一次开箱、设置、退出）。运行时由 `runtime/menu.rs` 的 `build_context_menu` 按当前设置实际组装菜单，在转发后 4 项内核入口外，另追加免打扰（固定空白区）、散步频率与「聊一句…」（`ContextAction::QuickChat`）等运行时项；当前验证期临时隐藏前 5 项 `MENU_ACTIONS` 并穿插 6 项避障/跳跃/状态调试项。
- 实例档案在 `<数据根>/instances/<id>/profile.json`，存数值、位置、窝、心思进度与关于主人的记忆。每 30 秒与退出时写，先写临时文件再改名。启动时读回，离线时间猫当成睡了一觉补算，最多八小时；电脑重启过就补一个开机信号。运行中睡眠唤醒也补算，一拍的 dt 最多算五秒，不补的话睡一夜数值不动。坏档案改名成 `.broken` 后照常启动。
- 手动提醒在 `<数据根>/config/reminders.json`，命令行改完会通知运行中的实例重读。

## 7. 大模型

接入点在运行时，内核不知道有没有大模型。`whisker-llm` 支持 OpenAI 兼容与 Anthropic Messages 协议的流式对话与工具调用（按 `base_url` 自动识别，如含 `/anthropic` 或以 `/v1/messages`、`/messages` 结尾），预设 DeepSeek 与 GLM。

- 内核只产出说话意图 `Effect::Speak { text, ms, reason }`：`reason` 说明想说的是哪一类；`text` 只有手动提醒才有内容，是主人写的那句，而且内核已经说了。运行时先问 mod 的 speech 钩子要话，再决定要不要让大模型接着说。
- 配了大模型：`runtime/brain.rs` 把身份、此刻的现状、对主人的了解、刚发生的事与能力清单发出去；`runtime/context.rs` 通过 `bio_temperament_summary` 基于 `CapabilityView` 与 `TrustState` 注入 25–40 中文字的自然语言气质状态摘要（不暴露裸浮点数值）。大模型回了不同的话就换掉气泡，回了和钩子给的一样的话不重复说；回了空就只当它做过事。请求失败时按 `llm_fail.rs` 里与开箱第四幕共用的结果表说话：配置类错误每次启动说一次，临时类错误每小时最多说一次，其余只记日志，聊天失败一律按同表回答；说过失败后第一次成功补一句接通了。
- 没配：`brain` 根本不创建，`Effect::Speak` 只问 mod 的 speech 钩子，不转给谁。
- speech 钩子给的话就是大模型被告知的那句。大模型的换说法晚到时，气泡里正说着别的就不换，宁可不说；气泡里还是钩子给的那句，或者已经收了，才换。被拦下的那句主人看不到，只记进实例日志的 `llm` 行，不另找机会补说。
- 大模型的话经 `clean_speech` 整理成一句：去掉成对包住整句的引号，换行并成空格，再交给 `World::say` 截到 48 字。
- 请求在工作线程里发，结果经 channel 回主循环，工作线程不碰内核。反应与聊天各只许一件在等：大模型慢的时候连来几件事，排成一串会让几分钟前的话这时候才冒出来。
- 能力清单就是工具表 `brain::tool_defs`（共 9 项内置工具）：伸懒腰（`stretch`）、扑（`pounce`）、喝（`drink`）、吃（`eat`）、记事（`remember`）、忘事（`forget`）、加提醒（`set_reminder`）、查提醒（`list_reminders`）、取消提醒（`cancel_reminder`）。描述里写清楚什么时候用，大模型靠它决定调不调。工具经 `run_tool` 执行，动作走内核的 `Event::Perform` 与 `Event::Action`，不绕过内核。伸懒腰、扑、喝、吃一轮回复里同一种只做一次，一轮回复最多做 16 个工具调用（`MAX_TOOL_CALLS_PER_REPLY`），模型看不到工具结果，拦下的只记日志。猫自带的工具名单在 `driver::BUILTIN_TOOLS`，mod 登记的工具由运行时同步进脑子，见第 8 节。
- 配置在 `<数据根>/config/llm.toml`：`provider`、`model`、`api_key`、`base_url`、`enabled`，写错字段名直接报错。没有配置文件时仅检查环境变量 `DEEPSEEK_API_KEY` 与 `ZHIPU_API_KEY`，**DeepSeek 优先**（不读取 `ANTHROPIC_API_KEY` 或 `OPENAI_API_KEY`；仅当 `llm.toml` 指定 `provider = "custom"` 且未填 `api_key` 时，按 `env_key_name` 回退读取 `API_KEY`）。`enabled = false` 压过环境变量。key 不进日志：`Provider` 的 Debug 是手写的，错误消息里的 key 也换成占位符。
- 人设在 `<数据根>/config/persona.toml`：`name`、`traits`。不写用默认的“团子”。
- 关于主人的记忆是实例档案里的 `memory`，最多 60 条、单条 200 字，读回时也按这个收，每次思考都整份带进提示词。`status` 里叫 `llm.notes`，同一份 JSON 顶上的 `memory` 是进程的内存占用。没配大模型时记忆也存在，配上就能用。聊天历史只留在内存里，最近 12 条，每条最多 500 字，退出即忘。
- 发出去的只有软件名与类目，窗口标题不进提示词。主人说的话最多 500 字，超了管道上就报错。
- `voocat llm ping` 探活，读配置、发一句最短的话、报耗时，没启用时分清是配置里关了还是没配。`voocat chat --text 话` 把话转给运行中的实例，回答出现在气泡与日志的 `say` 行；没配大模型时报错。
- 测试里的脑子用 `Brain::fake`，应答函数由测试给，不开网络。`Brain::start` 会真的发请求，测试里不要碰。

## 8. mod

mod 站在内核之外，与大模型一样从外面接进来，边界见 `docs/DECISIONS.md` 的 ADR-010，写法见 `docs/MODS.md`，样例在 `examples/mods/`。

- 一个 mod 是 `<数据根>/mods/<id>/` 下的一个目录，`mod.toml` 加 `init.lua`。装不上的只在报告里，不拦实例：报告进实例日志的 `mod` 行，`voocat mod list` 也一直看得到。一个实例最多装 32 个。
- `whisker-mod` 的 `ModHost` 管 Lua 沙箱与登记结果，不认识内核与 OS。运行时这一侧的接线全在 `runtime/mods.rs`：进回调前把现状刷成一份 JSON 快照递进去，回调交出的 `Intent` 由 `apply_mod_intents` 翻成 Event。这是 mod 影响猫的唯一通道。
- 四个入口：speech 钩子挂在 `Effect::Speak` 上，signal 钩子吃 `World::take_signals` 取出的信号，定时器每秒看一次，工具挂在 `run_tool` 上、与大模型调工具同一条路。
- 内核不带话。心思只交出说话意图 `Effect::Speak`，见第 7 节；`Reason::key` 是给钩子挑话用的名字。话由 speech 钩子给，默认台词是编进程序的内置 mod `default-lines`，源文件在 `crates/voocat/builtin/`。停用 `default-lines`，猫就只剩动作。
- 内置 mod 与盘上的 mod 走同一条装载路、同一个沙箱。盘上有同 id 的目录就用盘上的。装载顺序是盘上的在前、内置的在后：speech 钩子装在前面的说了算，用户放的 mod 该压过随程序发的那份。个数上限里先给内置的留位子。
- 停用是 mods 目录里一个 `<id>.disabled` 空文件，`voocat mod disable|enable` 放或拿走它。做成文件不做配置表，就不用管两个进程同时改一张表。
- speech 钩子交回一句新话要 `speak` 权限，与 `voocat.say` 一个门槛；没声明的按越权作废。钩子还收到 `detail`，比如离开了多久、主人做了什么动作。
- 猫一次只说一句。猫正在说话时 mod 让它说的话排进队列，气泡空出来按先后说，最多四句，多了的丢掉并记日志。
- 定时器按单调时钟算间隔。`Clock::aged` 只把起点往回拨，墙钟不动，按墙钟算的定时器在测试里永远到不了点。
- 工具与人设补充在装完、重载后经 `Brain::set_mod_context` 整份换掉；有 mod 出错太多被停用、活跃数一变也重同步。没配大模型时这步什么都不做。
- 配色包：`voocat.look` 交一张表，`whisker-render` 的 `Look::with_overrides` 合进猫的配色，只认八个颜色名与 `#RRGGBB`。装完与重载后 `apply_mod_look` 换上去，写错的只记日志。键名只有渲染这份，mod 那边不校验，`voocat mod check` 借它验。
- 钩子与定时器回调出过的错由宿主攒着，运行时每进完一次 mod 取走记进日志。工具调用的错直接交给调用方。
- 分发：`whisker-mod` 的 `pack.rs`（含 `pack/zip.rs`）用 flate2 压缩与算校验和，zip 容器自己读写，只认不加密、不分卷、不用 zip64 的包。解包时每条路径都过检查，先全部解开核对校验和再落盘。`voocat mod import|export` 在 `commands/pack.rs`，装完当场验一遍，验不过撤回并放回旧版。
- `voocat mod check <目录>` 只装目标那一个目录。`voocat mod list` 与 `voocat mod reload` 经控制通道；`import`、`disable`、`enable` 做完也经它让实例重载。实例一律用 `--id` 选。`voocat sim-tool` 调一个工具，猫自带的与 mod 登记的都行，进实例日志 target 为 `tool` 的 `sim-tool` 日志行。

## 9. 构建与部署

全部走 `scripts/dev.sh`，命令清单见 `AGENTS.md`。

- **Win7 兼容构建与导入表验收（Wave 1）**：`scripts/check-win7-imports.py` 直接解析 PE32/PE32+ 静态导入表，确保应用层零高版本静态导入；`ureq` 内置 `webpki-roots` 根证书、不依赖系统证书存储，Rust 1.94 `std` 层 Win8/10+ 符号发布链接方案见 `docs/WIN7_COMPAT_BUILD.md`（真机行为待 Windows 真机复测）。
- **代码健康度与安全加固（Wave 2）**：全仓 1098 个源码文件全部控制在 600 行以内；`voocat::updater`（`updater.rs` 及 `install`/`prefs`/`sha256`/`zip_extract`）已完成 SemVer、URL、ZIP 与路径安全加固；`whisker-core`、`whisker-render`、`whisker-llm`、`whisker-mod` 与 `whisker-platform-win` 全量审计修复完成。

## 10. 硬红线与暗坑

### 远程操作

- SSH 落在 session 0，建窗口、查光标、整屏 BitBlt 一律被拒绝，带窗口的实例只能经 `scripts/dev.sh launch` 投到交互会话。被拒绝的调用与计划任务的写法见 `~/MyProjects/WINDOWS.md` 的「连接」。
- 交互会话若是断开连接的 RDP 会话，同样没有输入桌面：光标查询报拒绝访问，整屏截取报句柄无效。实例会降级成不跟随鼠标。验证上屏用 `voocat frame`，验证交互用 `sim-*`。真实鼠标消息这条路径要在会话连着时验。
- 正在运行的 exe 不能被覆盖。`scripts/dev.sh push` 会先优雅停掉远端所有运行中的 `voocat` 实例，再强杀残留进程与 `VooCat-*` 计划任务，并等待 `voocat.exe` 独占句柄释放后再覆盖；`scripts/dev.sh deploy [--debug] [--launch [id]]` 串联 `build`、`push` 与可选 `launch`。
- `scripts/dev.sh run` 在远端命令末尾加 `exit $LASTEXITCODE`，pwsh 自己的退出码不跟原生命令走，不加的话 2、3、4 都到不了 Mac。

### 窗口、输入与 windows crate

- 点击穿透靠切 `WS_EX_TRANSPARENT`。`WM_NCHITTEST` 返回 `HTTRANSPARENT` 依据 Win32 文档只对同线程窗口生效，未实测。
- 窗口带 `WS_EX_NOACTIVATE`，永远是后台窗口，抓不到窗口外的松开事件。拖动期间轮询左键状态，发现松手就补 `DragEnd`。真实拖动未实测，交互会话是断开状态。
- 菜单会把窗口提到前台，关掉后要把前台还给之前的窗口，否则键盘落到猫身上。
- windows crate 0.101：`PrintWindow` 与 `PRINT_WINDOW_FLAGS` 在 `Win32::Storage::Xps`，`BOOL`、`HRESULT`、`PCWSTR` 在 `windows::core`，`CreateNamedPipeW` 直接返回句柄不返回 Result。
- 钩子回调跑在主线程上，必须立刻返回，否则拖住整个系统的输入。回调里只记一个标记，查询留给主循环。
- 主线程停顿超过系统的超时，低级钩子会被悄悄摘掉，不报错。所以主循环上一轮用了 250 毫秒以上就重装一遍钩子，`Surface::rearm_sensors`；菜单开着的时间不算，模态循环里消息照常派发。系统超时的默认值是 300 毫秒，这条来自文档，未实测。
- 前台进程的路径按 pid 缓存 60 秒。pid 会被新进程复用，一直记着会把新进程的窗口记在旧程序名下。只过了交叉编译的 clippy，Windows 上未实测。
- 断开的 RDP 会话里感知器照样装得上，`GetLastInputInfo` 也读得到，只是没有输入可收；`GetCursorPos` 读不到。验证感知逻辑用 `sim-focus`、`sim-idle`、`sim-session` 注入。
- 枚举桌面窗口要排除被 DWM 隐藏的与工具窗口，否则名册里全是看不见的东西。`DWMWA_CLOAKED` 查询受 `compat::supports_window_cloaking()` 门控（Win8 / 6.2+；Win7 恒返回 `false`），无 Aero / Classic 主题与 `SolidFallback` 分级下禁止扩展玻璃边框。
- Win7 兼容与 DPI 动态解析：`whisker-platform-win::compat` 使用 `OnceLock` + `GetProcAddress` 动态加载 7 个高版本 Win32/NT 符号（`RtlGetVersion`、`SetProcessDpiAwarenessContext`、`SetProcessDpiAwareness`、`SetProcessDPIAware`、`AdjustWindowRectExForDpi`、`GetDpiForWindow`、`GetDpiForMonitor`），零 `Win32::UI::HiDpi` 静态导入；`WinPlatform::capabilities()` 暴露探测后的 `PlatformCapabilities` 快照。验收脚本与构建方案见 `scripts/check-win7-imports.py` 与 `docs/WIN7_COMPAT_BUILD.md`（Win7 SP1 待 Windows 真机复测）。
- DPI 与 RDP：`monitors::monitors()` 入口必须先调 `window::init_dpi()` 开启 Per-Monitor V2，否则枚举早于建窗时会拿到虚拟化逻辑坐标。`WM_SETTINGCHANGE`（`SPI_SETWORKAREA`）以及 `SessionEvent::RemoteConnect` / `Unlock` / `Resume` 都会触发重新布局；跨不同 DPI 显示器拖拽时，`driver::follow_monitor` 按新旧倍率等比换算 `drag_anchor`。四个原生 Win32 辅助窗（`settings_dialog.rs`、`debug_window.rs`、`onboard_input.rs`、`chat_input.rs`）均已接入 Per-Monitor DPI 缩放（按 `cursor_dpi_and_work` 或 `dpi_for_point` 结合 `outer_size_for_client` / `scale_dpi` / `UiFonts` 计算初始尺寸与字体）并处理 `WM_DPICHANGED` 动态重排或重建布局。

### 渲染

- tiny-skia 的 `post_*` 表示后执行：`a.post_concat(b)` 先 a 后 b，与 Skia 的同名方法含义相反。拼变换时从左往右读就是执行顺序。
- 镜像必须在最后：`draw_head_rig` 与 `draw_cover_paws_rig` 等子部位必须先在 192×192 朝右局部空间完成绕支点旋转、头部平移与歪头，**最后**再 `.post_concat(base)` 做水平镜像或转身缩放。若先镜像再绕未镜像支点旋转，右耳支点 `x = 147.5` 与镜像后位置 `x = 44.5` 相距 103 逻辑像素，转动时会直接飞离头部。
- 旋转角度单位统一为**度**：`Pose` / `RigPose` 中 `head_tilt`、`ear_l`、`ear_r`、`tail_lift`、`tail_wag`、`body_tilt` 均按度解释（仅 `lick_phase` 等相位字段为弧度）。历史上 `commands/render.rs`、`behavior.rs`、`onboard.rs` 的类弧度残留赋值已于 `fde9412` 修复（相关文件亦于 `bd82772` 拆分），新增动作继续严格使用度。
- `Canvas::clipped` 里的内容与裁剪形状共用同一个局部坐标系，靠 view 变换跟随。闭包里画的东西必须用裁剪形状的坐标，不能用画布坐标。
- 猫朝左时整只镜像，头在窗口的另一侧。`World::head_center` 跟着翻，画脸时的视线偏移也要翻。头的位置按身体形态取自 `BodyMode::head_center`，渲染与内核共用这一个出处。
- 绕支点的变换，比如压扁、歪头、甩尾，必须先在猫自己的 192×192 坐标系里算完，再整体平移到窗口里的落点。先平移再变换，支点会跑到猫头顶上方 96 像素处。
- 窗口永远是 192×288 的整窗，没有话也按整窗画。只画猫会让窗口高度在 192 与 288 之间跳，内核认的头也跟着错位。
- 姿态里出现非有限数会让整条路径画不出来。内核的 `Pose::sanitized` 先把这类值换回默认值，渲染侧也挡了一道。
- 字体文件用内存映射，不整个读进堆。微软雅黑 18.8 MB，读进来一只猫的私有内存 22 MB，映射后 2.1 MB，工作集从 29.4 MB 降到 9.2 MB，2026-12-15 在 Windows 上实测。
- 文字默认按像素直接写进画布，不经任何变换。要跟着道具转、压扁、挪动就用 `text::draw_t`，它把每个字形栅格成一小张预乘像素再带变换贴上去。变换给的是逻辑坐标，`draw_t` 自己换成像素上的等价变换，先折回逻辑、过变换、再放大回像素，顺序反了字就不跟着道具走。
- 开箱的道具画法在 `props.rs`：包裹、铭牌、罐头电话、信号波纹。只管画，什么时候动由开箱的状态机给；参数越界就地收拢，不是有限数回默认值。`voocat render --prop` 把一个道具的一段动作并排画出来，在 Mac 上看效果。

### 主循环与控制通道

- 帧与轮询是两回事。`ms_until_wake` 取“到下一帧”与“轮询间隔”里更早的，`tick_due` 才决定要不要推进节拍；窗口消息与轮询会把主循环提前叫醒，那时只更新状态，不多画帧。
- 控制管道显式设安全描述符，只放行本用户、SYSTEM 与管理员。默认描述符放行所有账户。
- 控制管道成帧逻辑在 `whisker-platform::framing`（可跨平台测试），Windows 侧 `whisker-platform-win::pipe` 在 R7 已改为重叠 IO（`FILE_FLAG_OVERLAPPED`），等连接、读请求、写回复与客户端整轮均带超时（`SERVER_CONNECT_TIMEOUT` / `SERVER_READ_TIMEOUT` / `SERVER_WRITE_TIMEOUT` / `CLIENT_TIMEOUT`），非完成路径会先 `CancelIoEx` 再释放栈上 `OVERLAPPED`。
- 单元测试中共有 13 项默认测试会绑定 `127.0.0.1:0` 本地回环假服务：`voocat` 的 `runtime::tests::onboard::*`（4 项）、`runtime::tests::settings_dialog::instance_and_fetcher::*`（1 项）与 `whisker-llm` 的 `client::tests::loopback::*`（8 项；同文件另含 2 项 `#[ignore]` 远端联调测试），离线沙箱会报 `PermissionDenied`，需允许本地网络后再验。
- 退出前等 200 毫秒，让管道线程把最后一句回复写完。退出前先放开请求通道，最后这 200 毫秒里来的请求立刻收到“实例正在退出”。
- 控制管道的线程只在出错时退出，退出前把原因写进共享的一格，主循环下一拍记一条 error。以前只往 stderr 写一句，经计划任务投出去的实例没人看 stderr，之后 `status`、`stop` 从此连不上却查不出原因。
- 请求办完了回复却送不出去，记一条 warn。未认领的超时请求已通过原子 CAS（`REQ_PENDING -> REQ_ABANDONED`）标为作废并跳过；仅已认领且超过 4 秒（含 500 毫秒宽限）的请求无法取消，办完后只留痕。
- 大模型每次读等 45 秒，整条回复最多 10 分钟，单行最多 1 MiB、整条流最多 4 MiB，读到 `[DONE]` 就停。实例退出时工作线程可能还卡在一次请求上，它不拦退出，进程结束它就没了，在途的问题记一句日志。
- 提醒表 `config/reminders.json` 谁都能改：命令行、实例里的大模型。改动一律走 `reminders::update`，在同目录的 `reminders.lock` 里读、改、写。锁文件放了 30 秒算持有者死了，会被清掉。等锁最多 3 秒，实例这边在后台线程上等，命令行那边在自己的进程里等。表里读回零间隔的条目算坏文件，报错并指出编号。
- 提醒表坏了不拦启动，记一条警告后不带提醒运行。

### mod

- 沙箱的闸：指令预算靠 Lua 的 hook，每一千条指令查一次，另挂调用钩子，每次进函数看一眼墙钟，一次回调超过 100 毫秒作废。只数指令拦不住 C 函数，排一张大表只算几条指令。hook 按线程挂，所以不给 mod `coroutine`：自己开协程就绕过去了。
- `__gc` 不能用。Lua 跑析构函数时 hook 不响，析构函数里一个死循环能把整只猫卡住。拦的办法是包 `setmetatable`，拒绝带 `__gc` 的元表。
- `pcall` 与 `xpcall` 是包过的。闸抛出的错 `pcall` 接不住，不然 `while true do pcall(f) end` 在预算用完之后停不下来。
- 模式匹配是自己照 `lstrlib.c` 移植的，走模式的匹配数步数，上限 100 万步。病态模式配 8 KB 的串在 C 实现上跑五秒以上，任何长度上限都不够。被查的字符串超过 8 KB 不给走模式；字面查找走线性那条路，自带 6400 万字节的上限。`gmatch` 的状态放在 Lua 表里、`gsub` 的输出上限跟着内存上限，不然这部分内存不受 Lua 的上限管，实测能把进程顶到几百 MB。
- Lua 5.4.9 在内存上限上报过一次错之后，紧急回收不再收走垃圾，直到有一次正常的 GC 步骤，一次越线会连成好几次失败。原味 mlua 也一样，根因未查。宿主在回调因内存不够失败后做一次完整回收。
- 2026-12-15 在 Apple Silicon 上实测，release 下烧完 500 万条指令 22 毫秒、50 万条 2.2 毫秒。调试构建里钩子慢四倍，全是函数调用的 mod 可能被墙钟闸误伤。只要挂了 hook，Lua 整体慢六成。
- JSON 递进 Lua 不用 mlua 自带的 serde 转换，走 `sandbox::from_json`：自带的那条把 `null` 变成空指针 userdata，`== nil` 是 false，`state.focus` 这类可空的字段一判就错。现状里给 mod 看的字段名也不能撞 Lua 的关键字，`local` 改成了 `local_time`。
- `ModHost::check` 只装目标那一个目录，旁边的 mod 不会在检查时被跑一遍。目录名按磁盘上的真实写法找，大小写敲错也对得上，对上之后照样拿真实写法去比清单里的 id。
- `voocat.look` 是登记期调的，只能查权限，不能走 `begin`，`begin` 会拒掉登记期。
- 重载 mod 会把定时器从头计时、连续出错计数清零、排着的话清空。重载在主循环上做，`init.lua` 跑多久主循环就停多久；停过一轮钩子会重装。命令行等待上限 5 秒（Windows 管道客户端底层 12 秒，管道线程等主循环 4 秒）就按超时回去，已认领的重载照样做完，结果用 `voocat mod list` 看。
- `commands/pack.rs` 把整个压缩包读进内存，上限 64 MB；解开后的上限在 `PackLimits`。这些是 Rust 这边的缓冲，不受 Lua 的上限管。
- 解包把条目名里的反斜杠当目录分隔符。Windows PowerShell 5.1 的 `Compress-Archive` 在条目名里写反斜杠，pwsh 7 与别的工具写斜杠，2026-12-15 在 Windows 上实测。`check_name` 自己照拒反斜杠，归一只在 `unpack` 里做，归完再过同一套检查。打包那一侧不放宽：盘上名字里带反斜杠的文件放进包里，对方解开来就成了目录。
- 运行时的测试夹具把本地时刻钉在下午三点半。headless 平台的时区是 UTC，测试跟着真实钟点走的话，UTC 5 点到 11 点里第一拍的早上好会让断言气泡的测试天天红。

## 11. 文件索引

完整源文件索引已独立到 `docs/FILE_INDEX.md`（避免主架构文档超过单次读取上限，并减少并行分支的行数冲突），由 `cargo run -p xtask -- index` 自动生成与校验。

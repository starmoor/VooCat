# 开发路线

> 先 Windows，后 macOS。每轮流程与验收记录的写法见 `AGENTS.md`。
>
> **归档说明**：已复审轮次（R0、R1、R2、R3、R3b、R4、R5、R6a、R7、R8、R8b、R9）的完整验收记录、实测数字、全量复审与全部 16 处历史 `未实测` 标注已无损迁至 `docs/ROADMAP_ARCHIVE.md`（其余活跃轮次的 `未实测` 保留在下方 R5b/R6b/R9b/R9c 行），下方仅保留活跃与未开始轮次。

## 状态表

| 轮次 | 目标 | 状态 | 验收记录 |
|---|---|---|---|
| R0–R5、R6a、R7–R9 | 共 12 轮历史里程碑（地基、渲染、感知、行为、注视、记忆提醒、大模型、mod 沙箱、多实例、设置、开箱、加固） | 已复审 | 全部实测数字、复审修复记录与 16 处 `未实测` 标注见 `docs/ROADMAP_ARCHIVE.md`。 |
| R5b | 大模型失败时的基础回应：按失败的原因说不同的话，欠费与限流、暗号不对、地址不对、连不上 | 完成 | 2026-12-15 实测：Mac 上不开网络单元测试与运行时集成测试覆盖全部条款，共新增 14 项测试。错误归类与猫的话收口到 `voocat/src/llm_fail.rs`，与 `docs/ONBOARDING.md` 第四幕结果表共用唯一出处；配置类错误每次启动说一次，临时类错误一小时最多再说一次，聊天失败一律按同表回答，说过失败后第一次成功说一句接通了。经审查子代理复审并修了三处边界问题：气泡被占时推迟消费恢复标记免得永久吞掉、恢复时不清空冷却免得限流抖动交替刷屏、聊天空回复不拼矛盾的接通文案。`scripts/dev.sh check` 通过。未实测：Windows 真机上带真实接口错误与恢复的实跑，以及开箱第四幕接入。 |
| R6b | mod 形象与分发：配色包、素材读取、zip 导入导出、默认猫的话搬进内置 mod | 进行中 | 2026-12-15 实测，交互会话仍是断开状态，靠注入，Windows 上没配大模型。内置的 `default-lines` 在 `mod list` 里标着内置。离开 90 分钟后解锁，猫说“咦，刚才去哪了？”。装上配色包 `shadow-cat` 后重载，`frame` 回传是蓝灰毛、黄眼睛的猫，日志记“配色用 mod shadow-cat 的”。`mod disable default-lines` 后 `mod list` 标“已停用，内置”，实例日志里那次重载没有它；等 46 秒再锁屏解锁，气泡是空的，没有新的 `say` 行；`mod enable` 后回来。`mod export` 打出 966 字节的包；`mod import` 同一个 id 不加 `--force` 报“已经装着”，退出码 1，加了就换掉并让实例重载。pwsh 7 的 `Compress-Archive` 打的、外面套一层文件夹并带着 `__MACOSX` 的包装得上。id 写成 `../x` 退出码 2，zip 不存在退出码 1。真机抓到一个坑：Windows PowerShell 5.1 的 `Compress-Archive` 在条目名里写反斜杠，包被拒收。解包改成把反斜杠当目录分隔符后再过同一套路径检查，5.1 打的包装上了，往上爬、盘符、设备名照拦。顺带修了三处：`export --out` 原先不要求 `--force` 就盖旧文件；`import`、`disable`、`enable` 选实例的选项名与别的命令不一致；`dev.sh run mod list` 是只读命令却不在超时重试名单里。装着五个 mod 的实例启动两秒时工作集 10.5 MB。未实测：真机上由大模型调用 mod 登记的工具，等充值后补；文件名不是 UTF-8 的 zip，比如中文 Windows 上某些压缩工具打的包；真实的鼠标交互。 |
| R9b | 统一动作系统、拎颈拖拽与随机中间动作框架：`BehaviorSpec`/`ActionRunner`/`MicroRunner`、`Held`/`Drop`/`Groom`/`Yawn`、9 个 `MicroAction` 与 `default-lines` 随机台词 | 完成 | 2026-12-15 实测：已在 `feat/r9b-action-system` 完成 `docs/ACTION_SYSTEM.md` §7 四步实现（`ce73c93`、`3bdaafc`、`64fd95c`、`fd28439`）及两路独立代码审查修复（`b309626`）（核心逻辑 + 运行时/AI 导航）后的全部 P1 与高价值 P2 修复：修复 `BodyMode::Lie` IK 忽略 `leg_dx`/`leg_lift`（`DreamKick` 生效）、镜像下 `TailGlance`/`GroomPause` 局部视线符号（抽 `local_to_pose_gaze_x`）、`Perform` 挂起 `Flavor` 保留与 `mind.observe` 同拍清空、`OnboardStart` 打断 `Held` 释放鼠标捕获、低缩放亚像素步进余数累积（`step_toward_accum`）、`start_drag` 清空 `pending`、`Quiet` 门控近光标兴趣、`MicroRunner` `dt_ms` 250ms 钳制、同拍/倒退 `Tick` 保留 `win_vel` 与 `current_rig`、惰性 `ActiveAction::idle_unstarted`、移除未用 `action_last`、统一 `crate::next_unit_f64`、`password_focus` 下 `Held` 与 `Perform`/`Flavor` 全链路拦截（`can_show_flavor`，含二轮独立复审补齐的 `Held`/`Drop` 物理态走 `tick_physical`、`Sleep` 自然醒来同拍补捂眼、朝向/注视/骨骼视线清零与 `CaptureMouse(false)` 同步清 `drag_anchor`）、`pending_flavor` 绑定来源动作防切动作残留、`Groom(HindLeg)` 淡入淡出共享 `hind_antenna` 视线权重、`step_toward_accum` 反向清余数、`FlavorReason::ALL` 编译期索引断言、`Flavor` 丢弃全部副作用意图并记录日志、`context.rs` 去重“正在”、`render.rs` 姿态与 `cli.rs` `USAGE` 对齐；拆分 `behavior/physical.rs`、`behavior/micro_specs.rs`、`world/tests/action_flavor.rs`、`runtime/tests/flavor.rs`，同步更新 `AGENTS.md`（含“改 A 必改 B”表）、`ARCHITECTURE.md`、`docs/MODS.md`、`docs/ACTION_SYSTEM.md` 与 `docs/FILE_INDEX.md`。Mac 离线沙箱验证通过：`cargo fmt --all -- --check`、`xtask index --check`（183 个文件，0 条超 700 行告警）、macOS（`--all-targets`）与 `x86_64-pc-windows-gnu` 双平台 `clippy -D warnings`。工作区测试 533 通过、10 失败（均为已知离线沙箱无法绑定 `127.0.0.1:0` 的回环测试：`voocat` 195/198，3 项 `onboard` 失败；`whisker-llm` 21/30，7 项 `client` 失败、2 项忽略），其余全绿：`whisker-core` 178/178、`whisker-mod` 79/79、`whisker-platform` 9/9、`whisker-render` 49/49、`whisker-platform-win` 0/0、`xtask` 2/2（同时更正此前笔误的 crate 名）。`voocat selftest` 全项 `[ok]`（headless）；`voocat --json bench`（debug 构建，headless，192×288，`scale=1.0`，`font_loaded=true`）`ok=true`，渲染 120 帧 avg 37.358ms / p50 42.717ms / p95 48.181ms / max 50.75ms，24 小时 86400 步 soak 548ms 通过（`max_signals_per_step=4`、`move_events=2791`、`speech_events=173`、`usage_spans=86`）。已用 `voocat render` 出图目视确认 `held`、`struggle`、`groom`、`yawn`（`yawn` 裸 `192×192` 右耳尖贴顶，整窗 `192×288` 完整无裁切）。未实测：上述 10 项需本地回环端口的测试、release 构建 `voocat bench`，以及 Windows 真机拖拽/坠落/遮罩与主循环实跑。 |
| R9c | 跳跃与窗口地形互动：单向窗口顶边平台、遮挡减法、双速随窗跟踪、精确抛物线 `Jump`、拖放吸附与 `window_terrain` 开关 | 完成 | 2026-12-15 实测：已在 `feat/r9c-terrain-jump` 按 `docs/TERRAIN_AND_JUMP.md` 分三步实现并通过每步独立审查修复：R9c-1 地形管线与 Z 序窗口采集（`0a97233`，修 5 P1 + 8 P2）、R9c-2 双速跟踪/`Behavior::Jump` 抛物线/`Drop` 连续吸附（`3614b22`，修 7 P1 + 9 P2，补充 `ID-24`/`ID-25`）、R9c-3 运行时接入/`settings.window_terrain`/`sim-windows`/`sim-jump`/`status` 地形字段与 `INV-T` 集成测试（`51fd6e9`，修 1 P0 + 3 P1 + 7 P2，补充 `ID-26`：解决 `sim-windows --json` 与全局 `--json` 冲突改名 `--windows` 并加 `Opts::parse` 断言、`PasswordFocus` 排在感知与 `Observe` 之前、`World::note_mono` 同步单调时钟防绕过 1200ms 稳定门控、`last_fast_poll` 记 `(id, MonoMs)` 消除切窗 100ms 延迟、`apply_patch` 损坏 TOML 隔离并保留 `current.window_terrain`、`parse_sim_windows` 严格校验、`terrain_recheck` 与 `focus_dirty` 解耦、`restore`/`start_sleep_plan`/`Walk` 对齐 `floor_y`、`support` 宽限期统一字段 `lost: true`，并拆分 `cli/tests.rs` 与 `runtime/tests/terrain_control.rs`、修正 `micro_tests.rs` 低缩放 `floor_y`）。随后完成 R9b+R9c 跨模块全体双路独立审查修复（逻辑 0 P0 / 4 P1 / 6 P2 + 导航文档 0 P0 / 5 P1 / 7 P2，补充 `ID-27`/`ID-28`）：失撑宽限期内冻结 `Walk` 且保留原目标不误判 `arrived`、`Drop` 180ms 落地缓冲在布局/跨屏复位时重进空中下落、`World::new` 贴地自动绑定 `WorkFloor` 且开箱结束校准支撑、边界 `dx` 在 6px 容差内仍强制精确助跑（`thresh=0`）、同 `mono` 快慢通道丢失合并计 1 次、快通道缩窄/改尺寸复核与局部遮挡判定、密码框聚焦期间菜单照料静音且同拍补捂眼（`driver.rs` 兜底拦截非 `Flavor` `Effect::Speak`）、布局/DPI 变更清空旧窗顶快照防误吸回、`sim-windows --clear` 刷新失败时置 `pending_real_snapshot` 暂停快通道轮询残留假 ID、Win32 `desktop.rs` 校验 `tid/pid == 0` 并区分瞬态错误、`xtask index` 首行校验收敛为 `//! `、抽取 `World` 共用辅助（`with_behavior`/`finish_immediate_drop`/`reset_terrain_state`/`settle_or_drop_after_reset`）、同步 6 份文档与新增 7 项回归测试（`world/tests/terrain_review.rs` 6 项、`runtime/tests/terrain_control.rs` 1 项）。Mac 离线全量验证通过：`cargo fmt --all`、`xtask index`（197 个源码文件，8 个资源/样例，0 条超 700 行告警，15 个位于 601–700 行）、macOS（`--all-targets`）与 `x86_64-pc-windows-gnu` 双平台 `clippy -D warnings`；工作区测试 584 通过、10 失败、2 忽略（失败均为已知离线沙箱 `PermissionDenied` 无法绑定本地回环端口：`voocat` 205/208，3 项 `onboard` 失败；`whisker-llm` 21/30，7 项 `client` 失败、2 项忽略；其余全绿：`whisker-core` 214/214、`whisker-mod` 79/79、`whisker-platform` 9/9、`whisker-render` 49/49、`whisker-platform-win` 0/0、`xtask` 7/7）；`voocat selftest` 全项 `[ok]`（headless）；`voocat --json bench`（debug，headless，192×288，`scale=1.0`，`font_loaded=true`）`ok=true`，渲染 120 帧 avg 37.208ms / p50 42.651ms / p95 48.099ms / max 49.059ms，24 小时 86400 步 soak 583ms 通过（`max_signals_per_step=4`、`move_events=2915`、`signals_total=100`、`speech_events=154`、`usage_spans=86`）。未实测：上述 10 项需本地回环端口的测试、release 构建 `voocat bench`，以及 Windows 真机 DWM 扩展边框/多 DPI/100ms 快通道滞后/Z 序遮挡/虚拟桌面/画中画/拖拽跳窗与热重载实跑。 |
| R9d | 躲窗后探头（US-9）与地形体感打磨：保持 `TOPMOST` + `Canvas` 局部反向裁剪、同步 `on_body` 命中测试、窗边垂腿/探爪微动作 | 进行中 | US-9 窗后探头（`behavior/peek.rs`）、窗后穿行（`behavior/pass.rs`）与 `Canvas` 局部裁剪/`on_body` 同步已落地（详见 `docs/TERRAIN_AND_JUMP.md` §7 与 §9）；窗边垂腿/探爪微动作（`docs/IDEAS.md` ID-01）待补（R9c 已完成）。 |
| R10 | macOS 移植：核心与 mod 零改动，补齐 `whisker-platform-mac`（透明置顶窗、状态栏、权限引导、窗口枚举） | 未开始 | |
| R11 | 长期陪伴与记忆增强：桌面内联快捷聊天栏、长期记忆分级压缩、每日使用回顾小结、昼夜节律与番茄钟陪伴模式 | 未开始 | 候选细项见 `docs/IDEAS.md`（ID-03/04/05/08/09）。 |
| R12 | 形象包与工程生态：`mod init` 脚手架与冒烟测试、PNG/声明式动作包扩展、`xtask snapshots`/`lint` 与确定性事件回放 | 未开始 | 候选细项见 `docs/IDEAS.md`（ID-11–18，含已并入 ID-18 的跨 crate 锚点，P1 工程护栏可在 R9d 期间前置落地）。 |

## 各轮验收标准

> 已复审轮次（R0–R5、R6a、R7–R9）的逐条验收标准见 `docs/ROADMAP_ARCHIVE.md`。

### R5b 大模型失败时的基础回应

- 猫说的话与 `docs/ONBOARDING.md` 第四幕的结果表是同一套，不另写一份。欠费与限流说「喵星电话卡欠费了」。
- 暗号不对、地址不对这类要人改配置的，每次启动说一次，之后只记日志。
- 欠费与限流、连不上、服务端出错这类可能自己好的，第一次说，之后一小时最多再说一次。
- 说过失败之后第一次成功，猫说一句接通了。
- 聊天失败时按同一张表说，不再一律说走神。
- 每条都有不开网络的单元测试。

### R6b mod 形象与分发

- 样例 mod 把猫换成另一身配色，`voocat frame` 回传看得到。
- 导入 zip 生效，导出再导入内容不变。
- 默认猫的话搬进内置 mod，卸掉它猫就只剩动作。

### R9b 统一动作系统、拎颈拖拽与随机中间动作框架

完整场景、五层架构、调度仲裁、公式、分步提交与验证矩阵见 `docs/ACTION_SYSTEM.md`（对应 US-16、US-17、US-18）。核心验收项：

- **底座重构**：引入静态零堆分配 `BehaviorSpec`、`ActionRunner`、`ActionPayload`、`ActionPlan`（上限 4 步）与 `CooldownBook`；拆分 `Chase` 为 `ChaseCursor`/`ChasePeer`；统一 `GazeOverride`；收敛 `Observe`/`Tick` 单一 `step_actions`（同 `mono` 不双倍步进）；移除冗余 `World::smoothed_pose`。
- **物理与生活主动作**：在拆分后 11 种主行为基础上新增 4 种（`Held`、`Drop`、`Groom`、`Yawn`）。`Held` 支持悬空垂腿与加速度惯性摆荡（不渲染人手）；**废弃 `DROP_OFFSET_Y = 44.0`**，`Drop` 自然回落到当前屏 `floor_y` 并带压扁缓冲。
- **双槽位 `MicroAction` 框架**：`detail_slot` + `expressive_slot` 通道互斥，帧率无关精确泊松竞争采样（`-expm1(-Λ*dt)`），三段包络（进入/维持/退出），接入 `Personality`（`[0.5, 1.8]`）与 `Needs`（`[0.3, 2.0]`）调制（合乘 `[0.25, 3.0]`），落地全部 9 个内置微动作（`scruff_struggle`、`held_curl`、`ear_twitch`、`sneeze`、`stumble`、`tail_glance`、`dream_kick`、`keyboard_mash`、`groom_pause`）。
- **低打扰与隐私**：全屏进入 `AmbientPolicy::Quiet` 抑制自主散步/追逐/盯鼠标/敲键盘与 `Flavor` 台词；捂眼期间可拖走，`Drop` 落地后若仍在密码框立即补捂眼。
- **随机台词（ADR-010）**：新增 `Reason::Flavor(FlavorReason)` 与 `SpeechGate`（不顶掉气泡、不唤醒睡猫、不走 LLM、同类 90–180s + 全局 45s 冷却），在 `crates/voocat/builtin/default-lines/init.lua` 补齐 10 组台词池（`held_calm`、`held_struggle`、`dropped`、`sneeze`、`stumble`、`tail_glance`、`type_mash`、`groom_pause`、`groom`、`yawn`）。
- **验证**：覆盖 `docs/ACTION_SYSTEM.md` §8 全部 `INV-A1..INV-A10`，并用 `voocat render` 出图肉眼确认拎起与挣扎姿态。

### R9c 跳跃与窗口地形互动

完整坐标契约、遮挡管线、双速跟踪、抛物线公式、接口增量与 US-9 预留见 `docs/TERRAIN_AND_JUMP.md`（对应 US-19）。核心验收项：

- **坐标与单向平台**：保持 `192×288` 整窗与 `WS_EX_TOPMOST`，仅建模可见窗口顶边（`FOOT_Y = 246` 逻辑 px），严格执行底部剔除带、顶部净空（站立 `246` / 跳跃目标 `262`）与 `clamp_point` 水平交集。
- **采集与遮挡**：`WindowInfo` 补 `pid`；Windows 侧改用显式 `GetTopWindow`/`GW_HWNDNEXT`（上限 2048）与 `DWMWA_EXTENDED_FRAME_BOUNDS`（回退 `GetWindowRect`），排除本进程窗口与工具窗；自顶向下水平区间减法遮挡（`MAX_WINDOWS = 64`、`MAX_PLATFORMS = 64`）；自主跳跃目标要求稳定 `1200ms`。
- **双速跟踪与随窗同行**：空闲 3000ms 全量快照；`World::tracked_window()` 非空时每 100ms 单窗轮询 `Platform::window_rect`；校验 `pid` 防 HWND 复用、单次位移 `> 400` 逻辑 px 防瞬移、快通道不清除 `Occluded`、连续 2 次丢失且 `>= 240ms` 后 `SupportLost -> Drop`。
- **跳跃与拖放吸附**：新增 `Behavior::Jump`（`JumpUp`/`HopAcross`/`JumpDown` 单跳，精确保顶点钳制时长抛物线，蓄力/飞行/落地三阶段，途中目标消失转 `Drop` 继承速度）；`Drop` 连续扫描防高速隧穿；`home_nest.y` 对齐 `floor_y` 且窗顶入睡不覆写 `nest`。
- **配置与测试**：`settings.toml` 新增 `window_terrain`（默认 `true`），自主跳跃受 `WanderFrequency != Off` 与全屏 `Quiet` 门控；新增 `sim-windows`、`sim-jump` 与 `status --json` 地形字段；覆盖 `INV-T1..INV-T10`。

### R9d 躲窗后探头（US-9）与地形体感打磨

- 保持 `WS_EX_TOPMOST`，复用 R9c 快通道与 `DWMWA_EXTENDED_FRAME_BOUNDS` 在 `whisker-render` 中反向裁剪猫身，露出窗口边缘探出的头与前爪。
- 裁剪矩形同步到 `on_body` 命中测试，遮挡区不误拦截下层窗口点击。
- 窗边垂腿/探爪微动作（ID-01）：站在 `WindowTop` 且距安全边较近时提升对应 `Detail` 微动作权重并补齐单测。
- headless `voocat render` 可复现探头裁剪帧并通过单元测试。

### R10 macOS 移植

- 核心与 mod 不改即运行，只换平台层。

### R11 长期陪伴与记忆增强

- 桌面内联原生快捷输入框（不嵌 WebView）直连现有聊天管线。
- 记忆条目分级压缩，长跑不膨胀且不丢失显式高权重事实。
- 基于按天 JSONL 焦点记录生成每日使用回顾小结（ID-05，无大模型时退回规则模板）。
- 可选昼夜节律与番茄钟陪伴模式，遵守低打扰原则。

### R12 形象包与工程生态

- `voocat mod init` 生成模板，`mod check --smoke` 离线冒烟验证。
- 按 ADR-002 定义并落地 PNG 序列帧或声明式动作包扩展格式（不破坏现有矢量骨架）。
- `voocat replay` 确定性事件录制与离线回放（ID-14，序列化 DTO 放 `voocat` 守住 ADR-007）。
- `xtask snapshots` / `xtask lint` 接入常规校验，拦截视觉回归与文档/红线漂移。

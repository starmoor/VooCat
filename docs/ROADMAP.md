# 开发路线

> 先 Windows，后 macOS。每轮流程与验收记录的写法见 `AGENTS.md`。
>
> **归档说明**：已复审轮次（R0、R1、R2、R3、R3b、R4、R5、R6a、R7、R8、R8b、R9）的完整验收记录、实测数字、全量复审与全部 16 处历史 `未实测` 标注已无损迁至 `docs/ROADMAP_ARCHIVE.md`（其余活跃轮次的 `未实测` 保留在下方 R5b/R6b/R9b/R9c 行），下方仅保留活跃与未开始轮次。

## 状态表

| 轮次 | 目标 | 状态 | 验收记录 |
|---|---|---|---|
| R0–R5、R6a、R7–R9 | 共 12 轮历史里程碑（地基、渲染、感知、行为、注视、记忆提醒、大模型、mod 沙箱、多实例、设置、开箱、加固） | 已复审 | 全部实测数字、复审修复记录与 16 处 `未实测` 标注见 `docs/ROADMAP_ARCHIVE.md`。 |
| R5b | 大模型失败时的基础回应：按失败的原因说不同的话，欠费与限流、暗号不对、地址不对、连不上 | 完成 | 2026-12-15 实测：新增 14 项测试覆盖错误归类与恢复文案（`voocat/src/llm_fail.rs`），完成子代理复审与 3 处边界修复，`dev.sh check` 通过。未实测：Windows 真机真实接口错误与恢复实跑，以及开箱第四幕接入。详见下方。 |
| R6b | mod 形象与分发：配色包、素材读取、zip 导入导出、默认猫的话搬进内置 mod | 进行中 | 2026-12-15 实测（断开交互会话注入）：`default-lines` 停用/启用、`shadow-cat` 配色、`mod export/import` 与 PowerShell 5.1 反斜杠路径兼容通过，5 mod 启动工作集 10.5 MB。未实测：真机大模型调 mod 工具、非 UTF-8 文件名 zip、真实鼠标交互。详见下方。 |
| R9b | 统一动作系统、拎颈拖拽与随机中间动作框架：`BehaviorSpec`/`ActionRunner`/`MicroRunner`、`Held`/`Drop`/`Groom`/`Yawn`、9 个 `MicroAction` 与 `default-lines` 随机台词 | 完成 | 2026-12-15 实测：四步实现（`ce73c93`..`fd28439`）+ 双路独立审查修复（`b309626`），533 通过 / 10 离线回环失败、`selftest`/`bench` 通过、`render` 出图确认。未实测：10 项本地回环测试、release `bench`、Windows 真机拖拽/坠落/遮罩与主循环。详见下方。 |
| R9c | 跳跃与窗口地形互动：单向窗口顶边平台、遮挡减法、双速随窗跟踪、精确抛物线 `Jump`、拖放吸附与 `window_terrain` 开关 | 完成 | 2026-12-15 实测：三步实现（`0a97233`..`51fd6e9`）+ R9b+R9c 双路全量复审修复（新增 7 项回归测试），584 通过 / 10 离线回环失败 / 2 忽略、`selftest`/`bench` 通过。未实测：10 项本地回环测试、release `bench`、Windows 真机 DWM/多 DPI/100ms 滞后/Z 序/热重载。详见下方。 |
| R9d | 躲窗后探头（US-9）与地形体感打磨：保持 `TOPMOST` + `Canvas` 局部反向裁剪、同步 `on_body` 命中测试、窗边垂腿/探爪微动作 | 进行中 | US-9 窗后探头（`behavior/peek.rs`）、窗后穿行（`behavior/pass.rs`）与 `Canvas` 局部裁剪/`on_body` 同步已落地（详见 `docs/TERRAIN_AND_JUMP.md` §7 与 §9）；窗边垂腿/探爪微动作（ID-01，`MicroId::LedgeDangle`）已于 `2b22ca9` 落地；窗后阴影按背景亮度自适应（`1610ea5`）、行走受阻原因与调试窗只读日志（`2926d3d`）及 headless `render` 探头裁剪复现（`db0ece7`）均已落地；待 Windows 真机验收（R9c 已完成）。 |
| R10 | macOS 移植：核心与 mod 零改动，补齐 `whisker-platform-mac`（透明置顶窗、状态栏、权限引导、窗口枚举） | 未开始 | |
| R11 | 长期陪伴与记忆增强：桌面内联快捷聊天栏、长期记忆分级压缩、每日使用回顾小结、昼夜节律与番茄钟陪伴模式 | 未开始 | 候选细项见 `docs/IDEAS.md`（ID-03/04/05/08/09）。 |
| R12 | 形象包与工程生态：`mod init` 脚手架与冒烟测试、PNG/声明式动作包扩展、`xtask snapshots`/`lint` 与确定性事件回放 | 未开始 | 候选细项见 `docs/IDEAS.md`（ID-11–18，含已并入 ID-18 的跨 crate 锚点；ID-16 `xtask lint` 已于 `03b8407` 前置落地，ID-11 `mod init`/`mod schema` 与 ID-18 `render` 内核采样/条带已于 `db0ece7` 前置落地，其余 P1 工程护栏 `ID-15` 等可继续在 R9d 期间前置落地）。 |

## 活跃轮次验收详情

### R5b（完成）

- **实测（2026-12-15）**：Mac 不开网络单测与运行时集成测试新增 14 项，错误归类与猫的话收口到 `voocat/src/llm_fail.rs`（与 `docs/ONBOARDING.md` 第四幕结果表共用唯一出处）；配置类错误每次启动说一次，临时类错误每小时最多一次，聊天失败按同表回答，恢复后首次成功补一句接通。子代理复审修复 3 处边界（气泡被占推迟消费恢复标记、恢复不清空冷却防刷屏、聊天空回复不拼矛盾文案），`scripts/dev.sh check` 通过。
- **未实测**：Windows 真机上带真实接口错误与恢复的实跑，以及开箱第四幕接入。

### R6b（进行中）

- **实测（2026-12-15，断开交互会话注入，未配大模型）**：`default-lines` 在 `mod list` 标为内置，`mod disable/enable` 生效（停用后无 `say` 行）；`shadow-cat` 配色包重载后 `frame` 回传蓝灰毛黄眼猫，日志记“配色用 mod shadow-cat 的”；`mod export` 输出 966B，`mod import`（含 `--force`、pwsh 7 嵌套与 `__MACOSX`、PowerShell 5.1 反斜杠路径）与非法 id/缺包错误码校验通过。顺带修复 `export --out` 防误盖、选项名对齐与 `dev.sh run mod list` 重试名单。5 个 mod 启动 2 秒工作集 10.5 MB。
- **未实测**：真机上由大模型调用 mod 登记的工具（待充值）、非 UTF-8 文件名 zip（如中文 Windows 部分压缩工具）、真实鼠标交互。

### R9b（完成）

- **实现与修复**：在 `feat/r9b-action-system` 完成四步实现（`ce73c93`、`3bdaafc`、`64fd95c`、`fd28439`）及两路独立代码审查修复（`b309626`），涵盖 `BodyMode::Lie` IK、`local_to_pose_gaze_x` 镜像、`Perform`/`OnboardStart`/`Quiet` 门控、`step_toward_accum` 亚像素余数、`MicroRunner` 250ms 钳制、`ActiveAction::idle_unstarted`、`password_focus` 全链路拦截（含 `Held`/`Drop` 物理态与 `can_show_flavor`）、`FlavorReason::ALL` 编译期断言与 `Flavor` 副作用丢弃，拆分 `behavior/physical.rs`、`behavior/micro_specs.rs`、`world/tests/action_flavor.rs`、`runtime/tests/flavor.rs` 并同步文档。
- **实测（2026-12-15，Mac 离线沙箱）**：`cargo fmt --all -- --check`、`xtask index --check`（183 文件）、双平台 `clippy -D warnings` 全绿；工作区测试 533 通过、10 失败（已知离线 `127.0.0.1:0` 回环：`voocat` 195/198 缺 3 项 `onboard`，`whisker-llm` 21/30 缺 7 项 `client`、2 忽略；`whisker-core` 178/178、`whisker-mod` 79/79、`whisker-platform` 9/9、`whisker-render` 49/49、`xtask` 2/2）；`voocat selftest` 全 `[ok]`；`voocat --json bench`（debug，headless，192×288，`scale=1.0`，`font_loaded=true`）`ok=true`（120 帧 avg 37.358ms / p50 42.717ms / p95 48.181ms / max 50.75ms，24h 86400 步 soak 548ms）；`voocat render` 目视确认 `held`/`struggle`/`groom`/`yawn`。
- **未实测**：上述 10 项需本地回环端口的测试、release 构建 `voocat bench`，以及 Windows 真机拖拽/坠落/遮罩与主循环实跑。

### R9c（完成）

- **实现与修复**：在 `feat/r9c-terrain-jump` 分三步落地并通过每步审查（`0a97233` 修 5 P1 + 8 P2、`3614b22` 修 7 P1 + 9 P2 + `ID-24`/`ID-25`、`51fd6e9` 修 1 P0 + 3 P1 + 7 P2 + `ID-26`），随后完成 R9b+R9c 跨模块双路全量复审修复（0 P0 / 9 P1 / 13 P2，补充 `ID-27`/`ID-28`，新增 7 项回归测试：`world/tests/terrain_review.rs` 6 项、`runtime/tests/terrain_control.rs` 1 项）。
- **实测（2026-12-15，Mac 离线沙箱）**：`cargo fmt --all`、`xtask index`（197 源码文件、8 资源/样例，0 条超 700 行告警）、双平台 `clippy -D warnings` 全绿；工作区测试 584 通过、10 失败（已知离线 `127.0.0.1:0` 回环：`voocat` 205/208、`whisker-llm` 21/30 2 忽略；`whisker-core` 214/214、`whisker-mod` 79/79、`whisker-platform` 9/9、`whisker-render` 49/49、`xtask` 7/7）；`voocat selftest` 全 `[ok]`；`voocat --json bench`（debug，headless）`ok=true`（120 帧 avg 37.208ms / p50 42.651ms / p95 48.099ms / max 49.059ms，24h soak 583ms）。
- **未实测**：上述 10 项需本地回环端口的测试、release 构建 `voocat bench`，以及 Windows 真机 DWM 扩展边框/多 DPI/100ms 快通道滞后/Z 序遮挡/虚拟桌面/画中画/拖拽跳窗与热重载实跑。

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
- 窗边垂腿/探爪微动作（ID-01，已于 `2b22ca9` 落地）：`MicroId::LedgeDangle` 仅在 `WindowTop` 且距安全边 `<= 16px` 时触发，含 3 种变体与 4 项单测。
- headless `voocat render` 可复现探头裁剪帧并通过单元测试（已于 `db0ece7` 落地：`--peek-clip`、`--occluder`、`--shadow-bg-luma`）。

### R10 macOS 移植

- 核心与 mod 不改即运行，只换平台层。

### R11 长期陪伴与记忆增强

- 桌面内联原生快捷输入框（不嵌 WebView）直连现有聊天管线。
- 记忆条目分级压缩，长跑不膨胀且不丢失显式高权重事实。
- 基于按天 JSONL 焦点记录生成每日使用回顾小结（ID-05，无大模型时退回规则模板）。
- 可选昼夜节律与番茄钟陪伴模式，遵守低打扰原则。

### R12 形象包与工程生态

- `voocat mod init` 生成模板（已于 `db0ece7` 落地，配套 `docs/mod.schema.json` 与 `voocat mod schema`），`mod check --smoke` 离线冒烟验证待补。
- 按 ADR-002 定义并落地 PNG 序列帧或声明式动作包扩展格式（不破坏现有矢量骨架）。
- `voocat replay` 确定性事件录制与离线回放（ID-14，序列化 DTO 放 `voocat` 守住 ADR-007）。
- `xtask snapshots` / `xtask lint` 接入常规校验，拦截视觉回归与文档/红线漂移。

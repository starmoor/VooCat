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
| R9d | 躲窗后探头（US-9）与穿窗/跳跃快修：局部反向裁剪、命中同步、窗边微动作、阴影改回固定值、调试窗拆分「跳上」「跳下」 | 进行中 | 2026-12-16 Windows 真机实测（`2926d3d`）：行走受阻原因、调试窗日志清空/复制、探头按钮均通过；`ID-02` 尴尬理毛逻辑自然但受限于 `FacePaw` 外观；`ID-01` 坐姿前腿不可见但歪头/尾动灵动（R9e 保留为通用发呆微动作）。已于 `8a51195` 撤回自适应阴影改回固定值并拆分「跳上」「跳下」，并续合 `ID-25`（`9386457`）、`ID-37`（`e89d976`+`68a5cd8`）、`dump-terrain`（`a9f8905`）与 `LedgeDangle` 重写（`9418608`），待 Windows 真机复测。 |
| R9e | 表现力、情绪与档案底座：坐姿舔毛重做、发呆歪头与真实猫写生、汤姆猫式炸毛与非对称顺毛、三元非对称情绪 `Affect`、年龄/品种与动态活泼度、拆箱翻新 | 进行中 | 动作设计以真实猫行为写生为本（见 `AGENTS.md`）；开发期允许直接调整存档与 mod 结构。已分别于 `dd9872a`（坐姿舔毛重做、非对称顺毛、`MicroId::HeadTilt`）、`3720e92`（三元情绪 `Affect`、年龄/品种与动态活泼度）、`bc7acc6`（拆箱翻新与便签/天线星芒/猫窝落户）、`9418608`（坐姿裁切/右耳/哈欠张嘴/扑跃毛刺/`LedgeDangle`/`ID-06`）、`62a7a2e`（汤姆猫惊吓剪影/四阶段顺毛/剧烈甩动）、`e36833a`（`ID-29` 头晕）、`6663b50`（`ID-32` 品种体型）及 `e3365c7`（三档气泡底座/盯鼠距离上调）完成功能面落地。待 Windows 真机复测。 |
| R9f | 统一互动道具系统与典型演出：`StageProp` 生命周期与三层渲染、带小桌的完整键盘敲击、独立踩奶动作、小木门退出演出 | 进行中 | 2026-12-16 在现有 `192×288` 整窗契约内完成功能落地：`2208c3d`（统一 `StageProp` 架构与敲键盘透视桌沿/四排键盘）、`c0f9a38`（独立 `Knead` 踩奶与软垫毛毯）、`21ed23d`（`Depart` 小木门退出演出、2 秒硬超时与二次跳过），并续合 `ID-30` 退出主题（`1609b4a`+`68a5cd8`）与 `ID-33` 互动道具扩展包（`1da20f9`），待 Windows 真机复测。 |
| R9g | Windows 现代 UI 升级（macOS 15 Sequoia 风格）与 Per-Monitor DPI：右键菜单、开箱输入浮窗、设置面板、调试窗口 | 进行中 | 2026-12-16 严守 ADR-002 / ADR-011 完成初版落地（`7cff76d`/`6cd5ad7`/`c10dd5d`），随后完成 R4–R8 演进（`49bc266`、`4814028`、`506936f` Anthropic 自动识别、`ac7e5dc` 拖拽卡死修复与响应提速、`da05835` 定型 17px 字体并移除临时调参卡、`ae422b9` 便携数据目录与自动迁移）、最终审计修复波（`30c73a3`）、R16–R20 设置与调试面板升级（`197d60f` 番茄钟与长期记忆摘要、`14bd944` `ID-34` `shadow_style` 接入），以及 Batch 3/4 窗口内嵌图标、Mod 会话令牌、调试窗气泡/SVG、共享文件选择框与调试窗 `usage --tokens`/回放浏览（`4c1517c`、`aba79ac`），待 Windows 真机复测。 |
| R10 | macOS 移植：核心与 mod 零改动，补齐 `whisker-platform-mac`（透明置顶窗、状态栏、权限引导、窗口枚举） | 未开始 | 使用 macOS 原生 AppKit 组件（原生菜单、毛玻璃、SF Pro/苹方、深浅色与 IME），不复用 R9g 的软件自绘 UI。 |
| R11 | 长期陪伴与记忆增强：桌面内联快捷聊天栏、长期记忆分级压缩、每日使用回顾小结、昼夜节律与番茄钟陪伴模式 | 进行中 | 候选细项见 `docs/IDEAS.md`（ID-03/04/05/08/09；已合入 `ID-08` 内联聊天栏 `6da9610`、`ID-03` 昼夜节律/腺苷 `580d827`+`68a5cd8`、`ID-04` 番茄钟状态与调试快捷按钮、`ID-09` 长期记忆分层只读摘要 `197d60f` 及 R15–R18 配套收口；Batch 3/4 补齐 `usage --tokens`（`ab360bc`）、记忆分级预算与 `usage --summary --llm`（`dbb6447`），待 Windows 真机复测）。 |
| R12 | 形象包、内容丰富化与工程生态：Mod v2 扩展性编排、台词/动作反馈丰富化计划（支持 mod 叠加）、`mod init` 与冒烟测试、PNG/声明式动作包扩展、`xtask snapshots`/`lint` 与确定性事件回放 | 进行中 | 候选细项见 `docs/IDEAS.md`（ID-12–17、ID-40、ID-41；已合入 `ID-16` `03b8407`、`ID-11`/`ID-18` `db0ece7`、`ID-12` `ce13dde`、`ID-15` `72113f5`、`ID-40` 9 个 `PoseVariant` 与视觉快照、R21–R27 Mod v2 扩展与运行时 `SpritePack` 桥接 `98eb05b`（含 `examples/mods/pixel-cat-v2/` 与 `docs/MODS.md` 同步）、`ID-17` 行为统计测试钩子与 `ID-23` 静态 SVG 地形诊断图 `a313a69`；R28 接入运行时序列帧渲染；Batch 3/4 合入 zip `0x7075` 与示例 Schema/像素回归（`dd62497`）、外部 mod 卸载去重与 MSVC 资源嵌入（`ab360bc`）、`mod init --template lua|pools|sprites`（`dbb6447`），以及 `SpriteStrip::from_png_strip` IHDR 预检、`mod check --smoke` 真实 PNG 校验与全量离线冒烟回归（`1f21e84`），待 Windows 真机复测）。 |
| R13 | 提醒系统可靠性加固与闹铃式演进（ADR-013）：一期修复持久化/确认绑定/防吞气泡/退出落盘/多实例防重响；二期补齐闹铃级重复日、开关、大模型管理与交互一致性 | 完成 | 已于 `docs/DECISIONS.md` ADR-013 定稿设计契约与默认规则；R13a（一期 `0c00535`）与 R13b（二期：R13b-1 调度与 CLI `8dd77e0`、R13b-2a 大模型工具与待触发摘要 `9ab5d8b`、R13b-2b 设置页启停/重复日/清理已完成 `522edce`、R13b-3 气泡「稍后10分」按钮与全链路持久化 `b8a7c11`/`da7fbaa`/`eef8374`）已全部落地（待 Windows 真机复测）。 |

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
- headless `voocat render` 可复现探头裁剪帧并通过单元测试（已于 `db0ece7` 落地 `--peek-clip`、`--occluder`；`--shadow-bg-luma` 已随 `8a51195` 一并移除）。
- 撤回 `1610ea5` 的窗后阴影自适应亮度采样（移除 `BitBlt` 定时读回与 `ShadowTracker`），改回零开销固定阴影值（默认 `[20, 24, 30]` @ `0.24`），并清理 `--shadow-bg-luma` 与冗余遥测（已于 `8a51195` 落地，待 Windows 真机复测）。
- 调试窗口将「跳上/切窗」拆分为「跳上」（严格更高）与「跳下」（严格更低，优先低窗再落地面）两个按钮，与「连跳最高」「跳回地面」语义互不重叠（已于 `8a51195` 落地，待 Windows 真机复测）。
- 窗口遮挡按统一「背景墙平面」模型重构 Z 序（`c283643`、`95edb14`，经 `c5d02c6` 合入）：自前向后遇到首个铺满工作区 `area` 的真全屏/最大化窗即截断，统一 `find_floating_window` 与 `windows_before_backdrop` 入口（含 `world/helpers.rs::restore_peek_pos_if_enclosed`），待 Windows 真机复测。

### R9e 表现力、情绪与档案底座

- **真实猫行为写生原则**：拒绝生硬拟人化，动画尽量取材真实猫咪习性（结合大头卡通比例适度收敛幅度）。
- **坐姿舔毛（`FacePaw`）重做**：前爪抬到嘴边并脱离躯干 `outlined_union`，抹脸阶段画在脸前（复用 `draw_cover_paws_rig` 同类头部局部层），视线锁定爪尖，消除“对着空气吐舌头”（顺带让 `ID-02` 尴尬理毛自然落地）。已于 `dd9872a` 落地（新增 `face_groom`、头部局部爪与前臂无缝衔接、舔爪低头锁定视线、抹脸眯眼与舌头置前，待 Windows 真机验证）。
- **发呆歪头微动作拆分与窗边细节**：将 `ID-01` 真机反馈灵动的「歪头 + 轻摆尾」拆出为通用 `Idle` 发呆微动作，不再依赖窗边条件；原 `LedgeDangle` 坐姿看不见的前腿探动改为更真实的窗边低头观察/上下点头测距（兼顾 `ID-39`）。`MicroId::HeadTilt`（`head_tilt`，不依赖窗边）已于 `dd9872a` 落地，`LedgeDangle` 窗边低头观察/上下点头视差测距/歪头打量重写（同步修复坐姿顶边裁切、右耳符号、打哈欠 `mouth_open` 与扑跃背脊毛刺）已于 `bad82f4`（经 `9418608` 合入）落地，待 Windows 真机复测。
- **炸毛剪影与非对称顺毛**：提炼经典卡通惊吓剪影（高拱背倒 U、背/腹/尾/头顶多处毛刺、绷直踮脚四肢、张开大爪、竖椭圆大眼配针尖瞳孔与张嘴）；`RigBlender` 对 `fur_puff` 采用非对称弹簧（炸毛快 `w ≈ 19`、顺毛慢 `w ≈ 3.5–4.5`），拉宽毛刺淡出区间并分阶段收嘴→落腿→舒耳→顺毛。`RigBlender` 非对称顺毛（顺毛 `w = 4.0`）与背/尾毛刺 `0.45`/`0.50` smoothstep 淡出于 `dd9872a` 落地，完整高拱背汤姆猫惊吓剪影（`high_arch`、`tiptoe`、`arch_hollow`、三趾张爪、头腹背多处毛刺与惊吓轮子 `cat/panic.rs`、竖椭圆大眼配针尖瞳孔及 `OnboardAct::Calm` 四阶段收嘴→落腿→舒耳→顺毛过渡）已于 `c059913`（合入 `62a7a2e`）落地（待 Windows 真机复测）。
- **三元非对称情绪 `Affect`（纯内核接口）**：独立于慢速 `Needs`，维护 `joy` / `fear` / `anger` 三个 `0.0..=1.0` 通道；`(0, 0, 0)` 为平静，`fear` 与 `anger` 可共存，`joy` 与 `max(fear, anger)` 满足冲抵互斥（`joy + max(fear, anger) <= 1.0`）；提供脉冲 `apply_impulse` 与指数衰减 `tick` 接口并暴露遥测（全量行为权重联动留到 `ID-31`）。已于 `3720e92` 落地（`affect.rs`、内存态 `World` 轻量脉冲钩子、`status --json` 与调试窗遥测），待 Windows 真机复测。
- **年龄、品种与动态活泼度**：档案新增 `age`（无寿命死亡）与 `breed` 字段；移除静态对立的 `chill` 字段，保留轻度先天底色 `temperament`，由先天底色、年龄曲线（幼猫活泼、老年慵懒）、肥胖 `weight`（越胖越难活泼但不锁死为 0）及疲劳/健康/肌肉量实时计算 `effective_lively`（`0..=100`，慵懒度为其补数）。已于 `3720e92` 落地（`stats/profile.rs` 8 品种与年龄曲线、`profile.json` v2 升版、调试窗编辑 `先天底色`/`年龄(月)` 与 `活/懒` 实时显示），待 Windows 真机复测。
- **拆箱翻新（对齐 `docs/ONBOARDING.md`）**：包裹附带展示品种与年龄的「猫星寄出便签」；第二幕改为左右上蹿下跳躲避光标并随时间/追逐减速喘气让用户捉住安抚（无人操作超时兜底）；第四幕彻底移除罐头电话与白线，强化后腿天线与发光星星/信号波纹；第五幕砍掉无动作拖箱子平移，改为跑到角落展开猫窝安家。已于 `bc7acc6` 落地（`onboard/flee.rs` 追逐减速与 24 秒兜底、`props.rs` 寄出便签、`props/signal.rs` 发光四角星、`Settle` 展开 `Prop::Nest`、`docs/ONBOARDING.md` 超时对齐），待 Windows 真机复测。

### R9f 统一互动道具系统与典型演出

- **统一 `StageProp` 架构**：合并 `pose.rs` 的 `Prop` 与开箱道具渲染，支持统一生命周期 `Entering(0..1)` → `Active(param)` → `Exiting(0..1)`、三层渲染锚点（`BehindCat` / `Mid` / `InFrontOfCat`）以及行为借用与打断自动退场。已于 `2208c3d` 落地（`whisker-core/src/stage_prop.rs`、`whisker-render/src/stage_prop.rs`、拖拽/隐私遮挡打断退场与开箱道具收口，新增 5 项单测），待 Windows 真机复测。
- **敲键盘（`Type`）重做**：在 `192×192` 猫画布内绘制倾斜透视小桌沿与完整 4 排错位键帽键盘（含空格、强调键与左右爪拍击键区高亮），严格按「猫身 → 桌键 → 双前爪」分层。已于 `2208c3d` 落地并在 `21ed23d` 修复近侧后爪遮挡分层（`render --pose type` 出图确认），待 Windows 真机复测。
- **独立踩奶（`Knead`）**：保留现行柔和交替轻拍并升级为独立行为，搭配软垫/毛毯、慢节奏按压、肉垫微张与眯眼。已于 `c0f9a38` 落地（`Behavior::Knead`、抚摸后满足度触发、`stage_prop/blanket.rs`、`DebugTrigger::Knead` 调试窗直触与 `render --pose knead` 出图确认），并在 `21ed23d` 同步修复后爪分层与拆分 `behavior/jump_pose.rs` 保持单文件 `<= 600` 行，待 Windows 真机复测。
- **退出演出（`Depart`）**：点托盘/窗口退出时播放约 `1.2–1.5s` 小木门离场动画（复用 `Canvas` 局部裁剪做门框裁切，猫钻入后门合上缩回）；硬超时 `2.0s`，且 `voocat stop` / `SIGTERM` / 系统关机 / 二次点击退出立即跳过。已于 `21ed23d` 落地（`depart.rs` 1.35s 演出与 2.0s 硬超时、`stage_prop/door.rs` 门框裁切与低头穿门、`Event::RequestQuit`、`UiEvent::Shutdown`、`WM_QUERYENDSESSION`/`WM_ENDSESSION`、二次退出立即跳过与 `render --pose depart` 出图确认），待 Windows 真机复测。

### R9g Windows 现代 UI 升级（macOS 15 Sequoia 风格）

- 严守 ADR-002 / ADR-011（不嵌 WebView、保持单 exe 与低内存、零新增外部依赖），参考 macOS 15（Sequoia）成熟克制的浅色视觉风格（圆角、细描边、柔和投影、分组内嵌卡片、胶囊选中态、清晰开关/分段控件；不做液态玻璃），借助 `tiny-skia` 分层自绘与纯色哑光 `#F5F5F7` 底板，配合 Win11 DWM 浅色标题栏/文字/边框（`DWMWA_USE_IMMERSIVE_DARK_MODE=0`、`DWMWA_CAPTION_COLOR`、`DWMWA_TEXT_COLOR`、`DWMWA_BORDER_COLOR`）与 `DWMWCP_ROUND` 圆角（未启用 Mica/Acrylic 以契合哑光质感并避免伪影；Win10 自动忽略不支持的属性回退），并补齐 Per-Monitor DPI 与 `WM_DPICHANGED` 缩放。
- 已按使用频率分步落地（待 Windows 真机复测）：
  - **共享主题、清单与弹出菜单（`7cff76d`）**：`whisker-render::ui` 自绘套件（仅归 Windows 使用，已隔离出 macOS 产物；R10 不复用）、`voocat` ComCtl32 v6 + PerMonitorV2 清单（`windres` 嵌入）、`VooCatPopupMenu` 分层置顶弹出菜单（双层投影、胶囊悬停态、矢量勾选、键盘导航、边缘翻转、`focus.rs` 排除，异常时回退 `popup_menu_native`）。
  - **开箱输入浮窗与设置面板（`6cd5ad7`）**：`BS_OWNERDRAW` 按钮/胶囊开关子类化与 `VooCatSegmented` 分段控件；开箱浮窗按锚点取 Per-Monitor DPI、保持独立可激活与中文 IME 兼容、第三幕/第四幕动态高度底对齐；设置面板 4 张分组白卡、细分隔线、`cue banner`、焦环、`DM_GETDEFID`、`focus.rs` 排除与 `WM_DPICHANGED` 原位重排保留输入。
  - **调试窗口（`c10dd5d`）**：紧凑圆角复选框、9 组内嵌白卡与 27 个数值输入框描边（含只读日志区白底与禁用覆盖框浅灰底）、显示器感知右上角停靠、滚动区无接缝重绘，以及 `WM_DPICHANGED` 重建保留快照、脏标记、未保存输入、日志与等比滚动位置。
  - **Windows 隔离、跟随深浅色与 R4–R8 演进（`2f1b822`、`49bc266`、`4814028`、`506936f`、`ac7e5dc`、`da05835`、`ae422b9`、`30c73a3`）**：隔离 Windows 自绘 UI（不进入 macOS 产物，R10 沿用原生 AppKit）；新增 `SEQUOIA_DARK`、注册表深浅色读取、`WM_SETTINGCHANGE`（`ImmersiveColorSet`）热更新、`DarkMode_Explorer` 滚动条/列表框及弹出菜单 `WM_NULL` 唤醒；字体与菜单参数已于 `da05835` 定型（17px 字体，移除临时调参卡片），并补齐拖拽卡死修复、大模型响应提速与日志可见性、Anthropic 协议自动识别、便携数据目录自动迁移及最终审计修复波，待 Windows 真机复测。

### R10 macOS 移植

- 核心与 mod 不改即运行，只换平台层；辅助 UI（菜单、设置、开箱输入、调试窗）直接采用 macOS 原生 AppKit 组件，不复用 R9g 软件自绘套件。

### R11 长期陪伴与记忆增强

- 桌面内联原生快捷输入框（不嵌 WebView）直连现有聊天管线。
- 记忆条目分级压缩，长跑不膨胀且不丢失显式高权重事实。
- 基于按天 JSONL 焦点记录生成每日使用回顾小结（ID-05，无大模型时退回规则模板）。
- 可选昼夜节律与番茄钟陪伴模式，遵守低打扰原则。

### R12 形象包、内容丰富化与工程生态

- **响应与动作反馈丰富化（ID-40）**：每类状态/触发原因至少具备 **3 句或 3 组对话**响应并带防连续重复抽取；每类交互/状态动作反馈以至少 **2 种变体**为保底最终目标；两类内容均支持通过 mod 持续叠加补充。
- **Mod 系统 v2 编排与扩展（ID-41）**：在保留 ADR-003/ADR-010 沙箱与 Event/Effect 边界的前提下，补齐声明式内容包与多 mod 池叠加合并、清单 `api_version`/优先级/依赖/冲突编排、受控动作/微动作与三档气泡/定点提醒出口、完整只读快照（稳定行为键/`Affect`/档案/地形）、扩展钩子与 mod 私有存储。
- `voocat mod init --template lua|pools|sprites` 脚手架模板（初版 `db0ece7`，v2 零 Lua 模板于 `dbb6447` 补齐，配套 `docs/mod.schema.json` 与 `voocat mod schema`），`mod check --smoke` 离线冒烟验证已落地并补齐 `sprites.toml` 真实 PNG 序列帧解码校验与全部 7 个官方示例回归（`1f21e84`）。
- 按 ADR-002 定义并落地 PNG 序列帧或声明式动作包扩展格式（不破坏现有矢量骨架）。
- `voocat replay` 确定性事件录制与离线回放（ID-14，序列化 DTO 放 `voocat` 守住 ADR-007）。
- `xtask snapshots` / `xtask lint` 接入常规校验，拦截视觉回归与文档/红线漂移。

### R13 提醒系统可靠性加固与闹铃式演进（ADR-013）

- **R13a 一期（已落地 `0c00535`，待 Windows 真机复测）**：
  - 保持 `reminders.json` 旧 5 字段向后兼容，追加可选持久化状态字段（`last_fired_ms`、`last_fired_day`、`done_at_ms`，预留 `snooze_until_ms`）；单次提醒点击「知道了」后经后台 `Worker` 落盘 `to = "once:done"` 与完成时间，已完成条目保留 7 天后自动清理。
  - 周期提醒缺省从当前时刻起算下一个间隔，并对 `last_fired_ms > now` 做系统时钟回拨重置；每日提醒持久化当日完成记录防止宽限窗内重启重弹。
  - 常驻 `AckRequired` 提醒气泡绑定提醒 ID 并接入待确认队列；大模型晚到改写仅在对应 ID 仍活跃时生效，失败回退不覆盖 `AckRequired` 提醒；快捷聊天与密码框捂眼打断时暂存未确认提醒并在结束后恢复。
  - 后台 `Worker` 保存线程句柄，退出前有界等待落盘完成；多实例复用中枢角色（`USAGE_HUB_LOCK`）仅由中枢实例触发提醒，并在变更后通知其余在线实例重载。
- **R13b 二期（已落地：R13b-1 `8dd77e0`、R13b-2a `9ab5d8b`、R13b-2b `522edce`、R13b-3 `b8a7c11`/`da7fbaa`/`eef8374`，待 Windows 真机复测）**：
  - 工作日 / 每周重复（`weekdays`）、单条 `enabled` 开关与 `snooze_until_ms` 核心调度已落地（`8dd77e0`）；设置页启停/重复日/清理已完成已落地（`522edce`）；气泡并排「稍后10分」按钮与全链路写盘/队列推进/多实例广播已于 R13b-3（`b8a7c11`/`da7fbaa`/`eef8374`）闭环。
  - 大模型工具补齐 `list_reminders` / `cancel_reminder`、`set_reminder` 绝对时间点 `at` 与 `weekdays`，并将待触发提醒摘要带入上下文（`9ab5d8b`）。
  - CLI 本地时区统一与 `enable`/`disable`/`prune`、单次提醒按 `at_unix_ms` 动态格式化已落地（`8dd77e0`）；设置页非法输入可见提示（`a7b5d8b`）与「清理已完成」按钮（`522edce`）已落地。
- **后续交互规划（定时提醒设置页精修）**：当前设置页仍沿用原 5 分页紧凑卡片；后续需参考成熟日程软件（如 Apple 提醒事项 / 日历）的极简克制交互重新设计定时提醒的排布与录入体验，避免字段拥挤同时杜绝冗余控件堆砌。

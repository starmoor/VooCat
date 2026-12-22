# 创意与候选任务队列

> 记录开发与审查过程中冒出的产品、交互、动作、mod 生态与 AI 工程友好度想法。**本文件不是承诺的路线图**；成熟条目经评审后再排入 `docs/ROADMAP.md`。
>
> **字段约定**：优先级 `P1`（高价值/低阻力，优先排期）、`P2`（中期增强）、`P3`（远期探索）；工作量 `S`（≤1 天）、`M`（2–4 天）、`L`（1 周+）。高收益 `P1` 工程护栏可在 `R9d` 期间穿插前置落地，不必等到 `R12`。

## 动作、交互与陪伴体验

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-36 | 开箱便签可编辑品种/年龄与趣味随机 | P3 | S | R9e 第一版「猫星寄出便签」以随机生成与清晰展示为主；第一幕便签品种/年龄编辑与趣味随机状态机已于 `69f6dfc` 落地，Win32 悬浮条与运行时接线已于 `6ad5e20` 落地（待 Windows 真机复测）。 |
| ID-38 | 扑空（`Pounce`）重做或按需精简 | P3 | S | 纯姿态层已于 `a8f2ab0`（经 `ce13dde` 合入）重做为低伏扭屁股蓄力 → 四爪离地腾空伸展 → 落地压扁缓冲（`pounce.png`）；`Pounce` 边界守卫与回归测试已于 `7338ec8` 落地；命中/扑空判定与扑空 `HeadTilt` 歪头反馈已于 `47c4a2b`（合入 `06bfaab`，待 Windows 真机复测）落地；水平位移、明确目标及无目标自主权重/精简由 `ID-44` 统筹推进。 |
| ID-39 | 真实猫行为写生细节库（如跳前上下点头测距） | P2 | S | 模仿真猫从高处跳下前通过头部上下微摆做视差测距等习性；因卡通猫头偏大，须收敛幅度与节奏。窗边微动作变体已由 `LedgeDangle` 重写（`bad82f4`，经 `9418608` 合入）兼顾，下跳蓄力视差测距已于 `1609b4a` 合入，`SlowBlink` 慢眨眼已于 `e487230` 落地，`PawShake` 轻甩单爪已于 `04a0c2f` 落地，`EarFlatten` 飞机耳已于 `371fbb7` 落地（R72 扩展宿主白名单纳入 `Knead`/`Groom` 以闭合连续轻戳反馈），`TailWrap` 坐姿卷尾已于 `104af16` 落地，`NoseLick` 轻舔鼻头已于 `a00abec` 落地，`BackRipple` 背毛轻颤已于 `4425187` 落地，`LoafTuck` 揣手收爪已于 `ce9d5cb` 落地，`WhiskerSplay` 探嗅张须已于 `616a9a0` 落地，`ChirpChatter` 看鸟咔哒已于 `6f3043f` 落地，`CheekRub` 蹭颊已于 `4233192` 落地，`TailTipFlick` 尾尖轻勾已于 `796dd96`（合入 `22c63a0`）落地，`EarSwivel` 听声转耳（雷达耳）已于 `1ecb7c9` 落地，`PawTuckShift` 换爪重垫已于 `58427a1` 落地，`ChinStretch` 抬头舒颈已于 `ac8b8eb` 落地，`NoseTwitch` 轻耸鼻尖已于 `1caf782` 落地，`ShoulderRoll` 轻舒肩胛已于 R77 落地（均待 Windows 真机复测），其他真实猫习性细节待续。 |
| ID-78 | 「专注里程碑解锁猫咪专属小口头禅与彩蛋动作」 | P2 | S | 当 `MilestoneSnapshot` 达成连续喝水/番茄钟/猫步/浇水等阈值时，解锁对应彩蛋台词与专属轻庆祝微动作；纯内核 5 档彩蛋引擎与 `sim-milestone` 已于 Batch 67（`bbd834c`）落地，待后续并入「我的猫咪」档案卡（待 Windows 真机复测）。 |
| ID-81 | 「午间小憩 / 晚安仪式」定时收尾陪伴模式 | P2 | M | 一键开启「晚安倒数 3 分钟」或午间小憩，猫咪缓步回猫窝蜷睡、柔化月光并伴随呼噜渐弱，帮助自然结束高强度工作（待真机体验整改后排期）。 |
| ID-82 | 「今日陪伴高光贴纸卡」本地透明留念图 | P2 | S | 复用透明贴纸渲染与脱敏里程碑数据，将今日专注时长、猫步数与当前心情合成为一张可收藏的本地 PNG 纪念贴纸；渲染原语与第 80 张基线 `highlight-card.png` 已于 Batch 68（`7fa9054`）落地（按真机反馈先隐藏 UI 入口保留底层能力）。 |
| ID-83 | 「昼夜音景自动切换」环境白噪音随时间柔化 | P2 | S | 当用户开启伴随环境音且允许随昼夜联动时，白天偏轻暖阳/呼噜、傍晚切细雨微噪、深夜柔和降噪并随月光护眼自动过渡，无需手动反复切换。 |
| ID-84 | 「桌面微天气实时天气同步」设置项 | P1 | M | 在设置窗口提供关闭 / 手动 / 实时天气同步模式，支持城市配置或可选自动粗定位，后台静默拉取免 Key 开放天气 API 映射为既有 5 档 `WeatherKind`（断网静默回退、`whisker-core` 保持零依赖）；全链路已于 Batch 70 落地（待 Windows 真机复测）。 |
| ID-85 | 「性格 × 心情概率互动引擎与自然鼠标逗猫」 | P1 | M | 强化 `Needs` + `Affect` + `Personality` 连续互动意愿与顽皮度曲线，废除受限小盒子的激光红点，改为鼠标在猫身旁晃动时按性格与心情有概率自然响应（拍爪/歪头盯/高冷无视），并统一 `StationaryActivityLock` 锁原地演出位移；已于 Batch 69–70 全链路落地（待 Windows 真机复测）。 |
| ID-87 | 瑞星小狮子式「桌宠微状态守护与趣味闲置小剧场」 | P2 | M | 借鉴早期经典桌宠瑞星小狮子（卡卡）“有存在感但不打扰”的陪伴气质：① 轻量状态守护——高专注/番茄钟或系统忙碌时切「戴小眼镜/举小盾牌安静站岗」微姿态；② 趣味闲置微剧场——长时间无互动时偶发擦屏幕、追飞虫、打呼噜吹泡泡、被鼠标惊到探头等无文案轻喜剧，严格服从全屏/会议/密码框静默门控。 |
| ID-88 | QQ 宠物式「生活仪式感、馋嘴互动与轻量养成彩蛋」 | P2 | M | 提炼 QQ 宠物最具“活物感”的交互设计（剔除重度弹窗与数值焦虑）：① 照顾仪式感动作补齐（洗澡/抖水甩毛/擦身）；② 饥饿或久未互动时的无弹窗馋嘴表现（蹭饭碗、翘尾张望、探头卖萌）；③ 节气/生日/领养日专属小道具彩蛋与随陪伴天数自然解锁的小玩具及成长徽章。 |
| ID-89 | 声音表现力升级：多情绪拟猫声谱与可选真实采样音色包 | P2 | M | 在现有零依赖程序化 DSP 合成底座（15 种语义音效，含吃猫条急切「喵嗷喵嗷」）之上，持续丰富撒娇咕噜、委屈短哼、打招呼颤音等情绪声谱，并探索通过 Mod 协议支持用户自选轻量化真实猫咪 WAV/OGG 音色包，程序化合成始终作为默认零资源兜底。 |
| ID-90 | 多槽位位掩码配饰系统重构（支持跨部位混搭与多槽位占件） | P2 | M | 将现有单选 `AccessoryKind` 重构为多槽位位掩码模型（`HeadTop` / `EarSide` / `Face` / `Neck` / `Back`）：① 跨槽位自由叠加（如草帽 + 围巾 + 眼镜同时佩戴），任意槽位位掩码重叠即自动互斥替换，天然支持连体头套/耳机（`HeadTop \| EarSide`）、系带披风（`Neck \| Back`）等跨槽位大件；② 大体积颈饰通过 `hides_collar` 软遮挡默认项圈、摘下自动恢复；③ 固定骨骼锚点与前后渲染层级，配置从单值平滑升级为 `accessories = [...]` 列表并预留 Mod 声明式配饰槽位接入。全链路（位掩码模型 + 圆框眼镜 + `accessories` 兼容迁移 + 设置页三卡片多槽位混搭 UI + CLI `--accessory` 逗号混搭）已落地（待 Windows 真机复测）。 |
| ID-91 | 熬夜睡觉提醒与通宵提醒 | P2 | S | 在现有深夜关怀（`ID-48`）与下班催收工（`ID-67`）基础上补齐分档夜猫子守护：① 超过可配置就寝时间（如 `23:30`）仍有键鼠活跃时温柔催睡；② 持续活跃至凌晨深水区（如 `02:00+` / `04:00+`）触发「通宵提醒」，关心喝水、护眼与尽早补觉，语气随猫性格与心情微调；③ 内置长冷却防刷屏，并严格服从全屏、密码框与免打扰静默门控。 |

## 记忆与大模型能力

> 既往条目（`ID-09`、`ID-10`、`ID-56`）均已落地并归档至下方「已吸收（留档参考）」。

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-86 | 「性格 × 心情 × 大模型对话 × 动作」四元联动闭环（持续演进） | P1 | L | 将现有零散单向边收敛为完整闭环：① 统一内核 `Personality`、`settings.toml` 性格滑块与 `persona.toml` 单一真相源，把品种、年龄、性格与瞬时三元情绪 `Affect`（`joy/fear/anger`）一并注入主对话提示词；② 补齐大模型对话反向回流，允许回复附带有界情绪脉冲并扩展可调用动作集（`knead`/`groom`/`yawn`/`nap`/`react_mood`），由内核守住冷却、幅度与物理态门控；③ 支持长期高频互动对性格的慢速有界微演化（首版闭环已于 `ca9219b` 落地，待 Windows 真机复测）；④ 二期深化已补齐高傲娇度「口是心非」情绪表达映射，并将显著对话情绪波动（`intensity >= 0.30`）脱敏沉淀至 `chat-affect.json` 接入今日回顾与陪伴周报（待 Windows 真机复测）。**开放持续补充**：开发过程中发现的新互动创意可随时追加迭代。 |

## Mod 生态与内容工具

> 近期候选条目（`ID-13`、`ID-41`）均已落地并归档至下方「已吸收（留档参考）」。

## 工程质量、调试与 AI 协作友好度

> 近期候选条目（`ID-17`、`ID-23`）均已落地并归档至下方「已吸收（留档参考）」。

## 已吸收（留档参考）

- **`pending_flavor` 绑定来源动作**（源自 R9b 二轮独立审查）：已在 `b309626` 直接落地为 `Option<(Behavior, SpeechCue)>`，切动作或过期后自动失效。
- **ID-16 `xtask lint` 架构红线与文档引用检查**：已在 `03b8407` 前置落地（`crates/xtask/src/lint.rs` 与 `lint/{docs,scan,tests}.rs`，零外部依赖），覆盖依赖红线、内核 OS 白名单、分层方向、文档路径/符号、子模块导航同步与路线图状态词 7 项检查，并接入 `scripts/dev.sh check`。
- **ID-27 CLI ↔ 控制协议双向契约与全局标志防冲突测试**：已在 `2c18e15` 落地（`crates/voocat/src/cli/tests.rs` 与 `crates/voocat/src/runtime/control/tests.rs`），验证子命令选项不声明全局 `--json`、`USAGE` 与 `dispatch` 同步、客户端发出的控制命令均被 `parse` 接收且全部 26 个命令分支往返通过。
- **ID-28 确定性种子化状态机不变量 Fuzz 测试**：已在 `3713a06` 落地（`crates/whisker-core/src/world/tests/fuzz.rs`，零依赖 `xorshift64`，3 组种子 × 1500 步），交错投递 `Windows`/`WindowTracked`/`Layout`/`PasswordFocus`/`Menu`/倒退 `MonoMs`/拖拽与跳跃，每拍断言平台上限、隐私静默、宽限期 `Walk.target` 不变、不滞空与 `Pose` 浮点有限。
- **ID-24 `JumpRejectReason` 结构化拒绝原因**：已在 `0d23d9a` 落地（`crates/whisker-core/src/behavior/jump.rs` 及 `voocat` 控制面），11 个变体保持既有中文 `Display` 并向 `sim-jump --json` 透传 `snake_case` `reason` 字段。
- **ID-26 `sim-windows --file <path>` 加载地形 JSON fixture**：已在 `dc348f8` 落地（`crates/voocat/src/cli.rs` 与 `crates/voocat/src/commands/control.rs`），支持 `-` 读标准输入、沿用 64 KiB `MAX_LINE` 上限，并与 `--windows`/`--clear` 严格互斥。
- **ID-01 窗边垂腿 / 探爪微动作**：已在 `2b22ca9` 落地（`MicroId::LedgeDangle`，`Detail` 槽位，3 种姿态变体），仅在站在 `WindowTop` 且距安全边 `<= 16px`（按 DPI 缩放）时触发，离边即收，附带 4 项回归测试（`crates/whisker-core/src/behavior/micro_ledge_tests.rs`）。
- **ID-02 扑空 / 高处摔落后尴尬理毛**：已在 `fa6f9fc` 落地（`crates/whisker-core/src/behavior.rs` 及 `step.rs`/`drop.rs`/`enter.rs`/`select.rs`/`weights.rs`），`Pounce` 结束或落差 `> 180px`（复用 `HIGH_DROP_LOGICAL_PX`）后 10s 内将 `Groom` 权重乘 `2.8` 并锁定 `FacePaw`，入 `Groom` 后清除标记。
- **ID-20 `voocat render` 非透明包围盒与裁切自动诊断**：已在 `9097c3a` 落地（`crates/whisker-render/src/frame.rs` 新增 `FrameDiagnostics` 与 `Frame::diagnostics`，`crates/voocat/src/commands/render.rs` 在 `--json` 增报 `margins`/`clipped`/`is_clipped`/`opaque_pixels`/`total_pixels`/`fill_ratio`/`empty`/`bubble_overlap`）。
- **ID-11 `voocat mod init` 脚手架与清单校验 Schema**：已在 `db0ece7` 落地（新增 `docs/mod.schema.json` Draft 2020-12 清单 Schema，并在 `crates/voocat/src/commands/mods.rs` 新增 `mod init <id>` 与 `mod schema`，校验 `--out` 目录名与 `id` 一致且拒绝未带 `--force` 覆盖非空目录，生成目录可直接通过 `mod check`）。
- **ID-18 `render --pose` 复用内核采样器与多帧条带**：已在 `db0ece7` 落地（`crates/whisker-core/src/behavior/poses.rs` 暴露 `sample_preview_pose`，`crates/voocat/src/commands/render/poses.rs` 拆分姿态表并补齐跨 crate 锚点单测误差 `< 1e-3`，`crates/voocat/src/commands/render.rs` 支持 `--pose ... --frames N` 水平条带以及 R9d `--peek-clip` / `--occluder`；原 `--shadow-bg-luma` 已于 `8a51195` 移除）。
- **ID-19 `sim-drag --hold-ms` 与 `sim-micro` 注入命令**：已在 `db0ece7` 落地（`crates/whisker-core/src/behavior/micro.rs` 新增 `MicroId::as_str`/`parse` 与 `MicroRunner::force_start`，`crates/whisker-core/src/behavior/pass.rs` 校验宿主行为，`crates/voocat/src/runtime/control.rs` 与 `commands/control.rs` 接入 `--hold-ms` 定时补发 `DragEnd`、`sim-release` 提前松手与 `sim-micro <id>`）。
- **ID-29 鼠标绕猫转圈触发头晕**：已在 `1fa34d3`、`868cb5e`（经 `e36833a` 合入）落地（新增 `crates/whisker-core/src/behavior/dizzy.rs` 与 `dizzy_tests.rs`，提供共享入口 `BehaviorState::trigger_dizzy` 供后续剧烈甩动反应复用，与 `enter.rs` 同步在 `Sleep`/`Jump`/`Peek` 及隐私捂眼下拦截/清理，接入 `FlavorReason::Dizzy` 与 `whisker-render::cat::fx` 漩涡眼/星环特效，支持 `voocat render --pose dizzy`），待 Windows 真机复测。
- **ID-35 UI 浅色 / 深色主题跟随系统**：已在 `f2867ef`、`4b740df`（经 `2f1b822` 合入）落地（Windows 读取 `AppsUseLightTheme`、监听 `WM_SETTINGCHANGE(ImmersiveColorSet)` 热更新 `SEQUOIA_DARK`、DWM、自绘控件、菜单与 `DarkMode_Explorer` 滚动条/列表框），待 Windows 真机复测。
- **ID-22 `voocat dump-terrain` 脱敏桌面地形快照录制**：已在 `090b91e`（经 `a9f8905` 合入）落地（新增 `crates/voocat/src/commands/control/terrain.rs` 与 `runtime/control/terrain.rs`，仅经运行中实例控制面按白名单剔除 `title`/`app`/路径导出兼容 `sim-windows --file` 的单行 JSON fixture，支持 `--out <路径|->`、`MAX_WINDOWS`/`MAX_LINE` 裁剪与 8 类目往返），待 Windows 真机复测。
- **ID-06 按输入活跃度缩放 `KeyboardMash` 与 `HindLeg` 停顿**：已在 `bad82f4`（经 `9418608` 合入）落地（`crates/whisker-core/src/behavior/modulate.rs` 改为 `activity ∈ [0.25, 1.0]` 平滑 `smoothstep` 递增，`micro_poses.rs` 的 `GroomPause` 下放 `hind_antenna` 并保持 `>= 0.20` 不跨过 `0.15` 视线阈值），待 Windows 真机复测。
- **ID-25 随窗平移轻度惯性稳身微姿**：已在 `b1535ec`（经 `9386457` 合入）落地（`crates/whisker-core/src/world/{support,pose,tick,terrain,helpers}.rs` 在 `follow_platform` 中按 DPI `scale` 归一化注入屏幕空间稳身脉冲 `platform_sway ∈ [-1.0, 1.0]`，叠加克制反向倾身/翘尾微姿并指数衰减回零，不触发 `Held`，睡眠/悬空/捂眼/失撑自动清零，附带 3 项回归测试），待 Windows 真机复测。
- **ID-37 桌面/屏幕边缘探头**：已在 `73ffb35`（经 `e89d976` 合入）落地并于 `68a5cd8` 补齐左边缘探头对称回归（`crates/whisker-core/src/behavior/{state,peek,step}.rs` 新增 `PeekAnchor::ScreenEdge`、`plan_screen_edge_peek` 与自主漫步抵边触发，探头窗口严格留在工作区内并通过 `body_dx = -PEEK_CUT_X * hold_w` 在画布边界自然裁切、不产生窗口遮挡矩形与 100ms 窗跟踪，空桌面调试直触自动回退至最近合法屏边，附带回归测试 `world/tests/screen_edge_peek.rs`），待 Windows 真机复测。
- **ID-08 桌面内联快捷聊天栏**：已在 `260eaef`（经 `6da9610` 合入）落地（新增 `crates/whisker-platform-win/src/chat_input.rs` 原生 Win32 可聚焦紧凑浮窗，复用 Sequoia 视觉原语、Per-Monitor DPI、热切主题/字体与中文输入法 `IsDialogMessageW` 转发；通过双击宠物身体或右键菜单「聊一句…」唤起，经 `driver/brain_io.rs` 复用 `Ask::Chat` 管线并在开箱/离场/隐私捂眼/密码焦点下门控收起），待 Windows 真机复测。
- **ID-32 品种毛色图鉴、体型视觉缩放与年龄成长外观**：已在 `46ef1cb`（经 `6663b50` 合入）落地并扩展至 8/8 品种 + `age-senior` + 体型（新增 `crates/whisker-core/src/rig/physique.rs`、`crates/whisker-render/src/cat/coat.rs`、`breed_tests.rs` 及视觉快照基线，当前 44/44 快照通过，暂缓实机接线），待 Windows 真机复测。
- **ID-12 季节 / 节日示例 mod 配色包**：已在 `a8f2ab0`（经 `ce13dde` 合入）落地（新增 `examples/mods/winter-snow/` 与 `examples/mods/summer-soda/`，复用 `voocat.look` 8 色协议与 `speech` 钩子，在 `whisker-mod/src/host/gates.rs` 补齐 5 示例 mod 校验与排序覆盖/停用顺位测试），待 Windows 真机复测。
- **ID-03 昼夜节律与作息偏好**：已在 `580d827` 落地基础时段调制并于 `68a5cd8` 补齐腺苷睡眠压力曲线，待 Windows 真机复测。
- **ID-30 退出演出可选主题（猫窝 / 纸箱 / 任意门）**：已在 `1609b4a` 与 `68a5cd8` 落地（支持按时段/主题切换离场样式），待 Windows 真机复测。
- **ID-33 互动道具扩展包（饭碗、水碗、毛线球、猫抓板）**：已在 `1da20f9` 落地（复用 R9f `StageProp` 生命周期与三层渲染），待 Windows 真机复测。
- **ID-15 `xtask snapshots` 渲染视觉回归对比**：已在 `72113f5` 落地（批量渲染核心姿态/品种/道具/气泡基线 PNG 并校验零像素漂移）。
- **ID-04 番茄钟陪伴模式**：已落地（`crates/whisker-core/src/pomodoro.rs`、`crates/whisker-core/src/world/pomodoro.rs` 及 `voocat pomodoro` 命令面），支持专注/短休/长休状态机、暂停/恢复与专注期静默陪伴，待 Windows 真机复测。
- **ID-05 每日使用回顾小结**：已落地（`crates/voocat/src/usage_summary.rs` 及 `voocat usage --summary`），基于按天脱敏焦点记录汇总今日专注时长、类目分布并生成有猫味的规则模板回顾，待 Windows 真机复测。
- **ID-09 长期记忆分级压缩**：已落地（`crates/voocat/src/runtime/brain/memory.rs`），支持在记忆条目接近上限时按频次与时效分级汇总、保留显式高权重事实并防止提示词膨胀，待 Windows 真机复测。
- **ID-10 `Flavor` 脱敏微上下文 `detail`**：已落地（`crates/voocat/src/runtime/mods.rs`），在 `Reason::Flavor` 触发 `on_speech` 时透传脱敏 `focus_category`、`work_minutes`、`surface` 与 `pomodoro_phase`（严禁透传原始窗口标题与可执行路径），待 Windows 真机复测。
- **ID-13 `mod check --smoke` 离线冒烟引擎**：已落地（`crates/voocat/src/commands/mods_smoke.rs`），在隔离沙箱内模拟触发 `Flavor`、`signal` 与定时器回调并汇总报错、耗时与越权拦截报告，待 Windows 真机复测。
- **ID-14 `voocat replay` 确定性事件录制与离线回放**：已落地（`crates/voocat/src/replay.rs`），支持脱敏 NDJSON 事件录制与离线确定性回放复现状态机与隐私门控问题，守住 `whisker-core` 零依赖红线，待 Windows 真机复测。
- **ID-21 `doctor` 只读脱敏排障快照引擎**：已落地（`crates/voocat/src/commands/doctor/mod.rs`），一键汇总运行态、mod 清单、脱敏配置与最近日志/崩溃尾部，便于单 exe 场景排障，待 Windows 真机复测。
- **ID-31 `Affect` 情绪行为权重乘子联动**：已落地（`crates/whisker-core/src/behavior/affect_weights.rs`），将 `joy`/`fear`/`anger` 三元情绪接入行为选择权重乘子调制，待 Windows 真机复测。
- **ID-34 窗后阴影可选 `ShadowStyle::NeutralHalo` 零采样中性灰描边**：已落地（`crates/whisker-render/src/canvas.rs` 与 `crates/whisker-render/src/scene.rs`），在保持默认 `ShadowStyle::Dark` 44/44 视觉快照 0-diff 的同时新增固定中性灰 + 1px 微亮外轮廓选项，待 Windows 真机复测。
- **ID-41 Mod 系统 v2 编排、声明式内容包与扩展面**：已落地（`crates/whisker-mod/src/host/order.rs`、`crates/whisker-mod/src/host/pools.rs`、`crates/whisker-mod/src/kv.rs`、`crates/voocat/src/runtime/mods.rs`、`docs/MODS.md` 与零 Lua 官方示例 `examples/mods/cozy-lines-v2/`），覆盖清单 v2 编排、声明式 `pools.toml`、私有持久化 `voocat.kv`、三档气泡与 `voocat.micro` 受控出口，待 Windows 真机复测。
- **ID-42 层次化表情系统 v1/v2**：已落地（`crates/whisker-core/src/world/expression.rs` 与 `crates/whisker-render/src/cat/head/face.rs`），统一眼神、瞳孔、眉眼压迫、下眼睑与耳位/胡须连续微表情通道并与情绪状态叠乘，待 Windows 真机复测。
- **ID-17 `#[cfg(test)]` 确定性回放统计钩子**：已在 R18 `15e3a0f`（经 `a313a69` 合入）落地（在 `BehaviorState` 提供测试期行为/微动作计数快照与长时回归测试）。
- **ID-23 静态 SVG 地形诊断图导出**：已在 R18 `15e3a0f`（经 `a313a69` 合入）落地零依赖静态 SVG 地形诊断图导出（`voocat dump-terrain --from-file --svg`），待 Windows 真机复测。
- **ID-07 多猫传染性打哈欠与伸懒腰**：核心已在 R19 `efd908d`（经 `e9f5449` 合入）落地（`PeerAction`、`Event::PeerAction`、`behavior/contagion.rs` 与 `contagion_tests.rs`，600px、2–5s 窗、90s 冷却防连锁）；运行时广播接线已在 R20 `6e3f9d4`（经 `07964d2` 合入）闭环，待 Windows 真机复测。
- **ID-40 响应与动作反馈丰富化计划（台词 ≥3 / 动作 ≥2 保底，支持 mod 叠加）**：已落地（① `crates/voocat/builtin/default-lines/init.lua` 全部 32/32 台词池已 ≥3 句、共 98 句且具备按池防重复抽取 `pick_no_repeat`；② 照顾互动 6 动作确定性 ≥2 变体行为与微动作反馈已在 `db34ca9` 落地；③ 多 mod `pools.toml` 池叠加与声明式内容包底座已随 `ID-41` 落地），待 Windows 真机复测。
- **ID-43 番茄钟桌面直操与今日回顾一键入口**：已于 Batch 52（`f5496d4`）全链路落地（右键动态番茄钟启停/暂停/跳过/结束与实时倒计时、今日回顾一键气泡、设置页专注/休息分钟数持久化与原生 Sequoia 分组卡片），待 Windows 真机复测。
- **ID-44 激光红点逗猫玩法与真实水平位移扑击**：已于 Batch 52–53（`d1efff6`、`65afb03`、`d0f651c`）全链路落地（右键逗猫开关、潜行/蓄力/真实水平位移扑击、命中/扑空与 6 类安全退出、`sim-laser` 控制面、实机红点光晕拖尾与扑击尘土场景渲染及快照），待 Windows 真机复测。
- **ID-45 「钻纸箱躲猫猫」互动演出**：已于 Batch 52–54（`d431e17`、`5073cf9`、`947202f`）全链路落地（`PropKind::PeekBox` 三层渲染、`Hide`/`Swat`/`Pop` 三段状态机、近距探爪与点击蹦出、右键开关、`sim-peek-box` 与 3 张视觉基线），待 Windows 真机复测。
- **ID-46 小鱼干 / 猫条投喂演出与氛围情绪粒子**：已于 Batch 53–55（`d0f651c`、`9917aad`、`e88382d`、Batch 55）全链路落地（小鱼干/猫条道具与菜单投喂、程序化咀嚼音效 `SoundCue::Munch`、`SleepZzz`/`HappyHearts`/`NightMoon`/`MorningGlow` 全天候氛围粒子对接与 6 张基线），待 Windows 真机复测。
- **ID-47 「我的猫咪」档案成长卡片与快捷聊天历史**：已于 Batch 53（`65afb03`）落地（Sequoia 风格「我的猫咪」档案成长弹窗与编辑落盘、快捷聊天栏 `VK_UP`/`VK_DOWN` 历史翻阅与 IME 保护），待 Windows 真机复测。
- **ID-48 领养纪念日 / 节假日彩蛋与久坐/深夜主动关怀**：已于 Batch 54–55（`9917aad`、Batch 55）全链路落地（纯内核 `care_nudge` 纪念日/节日/久坐/深夜关怀引擎 + 运行态 30s 节流与静默门控接线），待 Windows 真机复测。
- **ID-50 情绪感知主动闲聊与显式记忆管理卡片**：已于 Batch 54–55（`947202f`、Batch 55）全链路落地（「我的猫咪」显式记忆增删管理卡片 + 45 分钟长冷却情绪感知主动闲聊与离线降级），待 Windows 真机复测。
- **ID-49 可拨动桌面毛线球与多猫近距离社交互动**：已于 Batch 55–56（`2b414ac`、`c5c9b5e`、`183ed3d`、`6e37349`）全链路落地（滚动毛线球物理状态机、多猫近距离 `Sniff`/`PlayChase`/`CuddleNap`、`sim-yarn`、右键开关与实机场景直连及 2 张基线），待 Windows 真机复测。
- **ID-51 桌面微天气氛围窗景（晴光 / 细雨 / 飘雪 / 落叶）**：已于 Batch 56–57（`278ce9d`、`6e37349`、`020683b`、`e159f6b`）全链路落地（微天气状态机与猫专属反应、`sim-weather`、微天气视觉层 `weather.rs` 与 4 张基线、实机渲染直连与右键循环切换），待 Windows 真机复测。
- **ID-52 「摸头呼噜」连抚节奏反馈与敏感区差异反应**：已于 Batch 56（`278ce9d`）全链路落地（按抚摸区域与连抚时长触发渐进呼噜与下巴享受，敏感区误戳偶发轻拍抗议/飞机耳），待 Windows 真机复测。
- **ID-53 迷你桌面便签 / 专注待办挂件（与番茄钟联动）**：已于 Batch 56（`183ed3d`）全链路落地（右键一键贴出今日便签挂件、最多 5 条目标勾选与猫咪庆贺联动），待 Windows 真机复测。
- **ID-56 对话性格滑块（粘人 / 傲娇 / 话痨度）与语气调制**：已于 Batch 57（`e159f6b`）全链路落地（「我的猫咪」性格倾向控件、TOML 持久化钳位、LLM 语气提示注入、离线规则调制与主动闲聊冷却联动），待 Windows 真机复测。
- **ID-54 「猫抓板解压」与「窗台晒太阳打盹」环境互动演出**：已于 Batch 57–58（`6e6665f`、`020683b`、`a17defe`、`98309ba`）全链路落地（午后暖阳晒太阳与高频敲键猫抓板状态机、`sim-env` 控制面、右键轻入口、实机 `ActivityOverlay` 暖光斑与木屑渲染直连及 2 张基线），待 Windows 真机复测。
- **ID-55 成就徽章与「猫咪相册 / 高光时刻」本地留念**：已于 Batch 57–58（`6e6665f`、`020683b`、`e159f6b`、`a17defe`）全链路落地（纯内核 `MilestoneSnapshot`、「我的猫咪」8 项真实里程碑徽章展示、`render_transparent_sticker` 384×384 透明 PNG 贴纸渲染与右键一键「拍一张贴纸」防覆盖落盘），待 Windows 真机复测。
- **ID-62 跨特性体验巡检与高耦合代码顺手内聚清理**：已于 Batch 58（`8a4e6a8`、`a17defe`）落地（审计并修复 7 大玩法两两互斥、6 类隐私/安全门控即时掩码、`MilestoneSnapshot` 番茄钟计数单调性、极端坐标溢出与 4 组种子 × 1200 步跨特性 Fuzz 回归，同时将 `pet_profile_dialog/layout.rs` 收敛至 509 行），待 Windows 真机复测。
- **ID-60 「陪伴周报 / 猫咪小日记」脱敏汇总与一键查看**：已于 Batch 59（`3289dda`）全链路落地（`usage_summary/weekly.rs` 聚合近 7 天脱敏焦点类目与运行期 `MilestoneSnapshot` 高光、零原始窗口标题/路径泄露，接入右键「本周陪伴周报」隐私门控气泡展示），待 Windows 真机复测。
- **ID-57 桌面「猫窝小基地」可摆放锚点与回窝蜷睡**：已于 Batch 59–60（`e641639`、`a2e9ac0`、`e7c64e2`、`572b9cb`）全链路落地（内核锚点与困倦/番茄钟自动归巢、`sim-nest` 控制面、暖绒猫窝前后分层视觉原语与 3 张基线、实机 `CozyNestOverlay` 渲染直连与右键放回开关），待 Windows 真机复测。
- **ID-58 纯程序化「呼噜 / 细雨 / 暖阳微噪」伴随环境音**：已于 Batch 59–60（`3289dda`、`572b9cb`）全链路落地（零音频文件无缝循环波形合成、`ambient_sound` 持久化、右键循环开关与 `AmbientAudioController` / Windows `PlaySoundW` 异步循环及全静默门控停播），待 Windows 真机复测。
- **ID-59 「踩踩肉垫印」趣味彩蛋与开机走场欢迎**：已于 Batch 58–60（`98309ba`、`e641639`、`a2e9ac0`、`e7c64e2`、`572b9cb`）全链路落地（肉垫爪印淡出原语与基线、内核触发状态机、`sim-pawprints`、实机 `PawprintsOverlay` 直连与右键「踩踩屏幕」入口），待 Windows 真机复测。
- **ID-61 多猫同屏小剧场（同步慢眨眼 / 轮流拨毛线球 / 互相蹭颊）**：已于 Batch 60（`b394cce`）全链路落地（`world/peer_skit.rs` 260px 距离阈值与 45s 冷却、`sim-skit` 控制面与双向契约测试，并纳入 `cross_feature_audit` 互斥/门控/Fuzz 审计），待 Windows 真机复测。
- **ID-66 「专注白噪音 × 番茄钟」音量微调与自动节奏联动**：已于 Batch 61（`1ef6201`）全链路落地（`ambient_volume`/`ambient_follow_pomodoro` 持久化、按音量缩放波形合成与增量重同步、右键三档音量与专注自动启停开关），待 Windows 真机复测。
- **ID-67 「下班 / 午休准点催收工」作息守护仪式**：已于 Batch 61（`1ef6201`）全链路落地（`off_work_hhmm` 严格 `HH:MM` 校验与持久化、`OffWorkGuard` 每日 30 分钟窗口单次温柔催收工及全屏/密码框/免打扰静默拦截），待 Windows 真机复测。
- **ID-63 「小配饰 / 季节头饰」程序化向量装扮（蝴蝶结 / 小围巾 / 草帽 / 星星发夹）**：已于 Batch 61–62（`cb0f626`、`c453637`、`1a2b20e`）全链路落地（`cat/accessory.rs` 四款骨骼锚定配饰与趴睡贴合精修、5 张视觉基线、透明贴纸兼容、`accessory` 持久化与右键一键换装），待 Windows 真机复测。
- **ID-64 「每日猫步计步器」与窗顶跳跃里程碑**：已于 Batch 61–62（`885d5ed`、`878f640`、`1a2b20e`）全链路落地（纯内核 `PedometerSnapshot` 与 `sim-pedometer`、跨特性 Fuzz 审计、接入「我的猫咪」成长卡片与陪伴周报脱敏步数亮点），待 Windows 真机复测。
- **ID-65 「快捷小闹钟 / 喝水伸懒腰」右键极简倒计时**：已于 Batch 61–62（`885d5ed`、`878f640`、`1a2b20e`）全链路落地（纯内核 `QuickTimerStatus`、5 类静默门控与离场静默修复、`sim-timer` 控制面及右键 15 分钟一键启停入口），待 Windows 真机复测。
- **ID-69 「本周 7 天专注活跃微条」成长卡片展示**：已于 Batch 63（`746d49b`）全链路落地（`usage_summary/weekly.rs` 零依赖跨午夜脱敏 7 日专注热度微条、接入「本周陪伴周报」与「我的猫咪」档案卡 `focus_week_bar`，顺带修复启动与 mod 重载同步 `settings.accessory_kind()` 的回显缺口），待 Windows 真机复测。
- **ID-71 「今日便签全清庆贺联动」与里程碑计数**：已于 Batch 63–64（`687e9fe`、`90eed1b`）全链路落地（纯内核 `Event::TodoAllCleared`、`MilestoneSnapshot.todo_clears`、`sim-todo-clear` 与 `runtime/driver/dialogs.rs` 便签全清自动联动触发），待 Windows 真机复测。
- **ID-75 「喝水打卡 + 便签全清」新成就徽章解锁与周报高光**：已于 Batch 64（`90eed1b`）全链路落地（`whisker-platform/src/pet_profile.rs` 新增「补水达人」「清单一扫光」成就徽章，`usage_summary/weekly.rs` 接入喝水与全清周报高光），待 Windows 真机复测。
- **ID-68 「桌面小水碗 / 一起喝水打卡」互动陪伴**：已于 Batch 63–64（`687e9fe`、`90eed1b`、`caab085`）全链路落地（纯内核 `world/water_bowl.rs` 与 `sim-drink`、右键「一起喝水打卡」菜单、`whisker-render::scene::water_bowl` 陶瓷水碗与涟漪水珠渲染原语、实机接入与第 75 张基线 `water-bowl-lapping.png`），待 Windows 真机复测。
- **ID-70 「猫咪气泡微边框皮肤」（云朵 / 暖杏便签 / 星夜微光）**：已于 Batch 63–65（`7792159`、`90eed1b`、`877c004`）全链路落地（`BubbleSkin` 渲染原语与 2 张基线、设置持久化与右键切换、实机 `SceneStyle` 直连），待 Windows 真机复测。
- **ID-72 「深夜护眼月光柔化」视觉模式**：已于 Batch 63–65（`7792159`、`90eed1b`、`877c004`）全链路落地（`apply_moonlight_tint` 预乘安全后处理、设置持久化与右键开关、实机直连与第 76 张基线 `moonlight-tint.png`），待 Windows 真机复测。
- **ID-73 「猫窝 / 小水碗桌面布局一键复位」防丢兜底**：已于 Batch 64–65（`eddf1e1`、`f04e017`）全链路落地（纯内核 `World::reset_prop_anchors()`、`sim-reset-props` 与右键「复位猫窝/水碗位置」确认气泡及隐私门控），待 Windows 真机复测。
- **ID-74 「气泡皮肤 × 深夜月光」实机渲染管线直连与持久化**：已于 Batch 64–65（`90eed1b`、`877c004`）全链路落地（`settings/appearance.rs`、`scene/overlays.rs`、`render_rig_with_style` 与 0-diff/透明背景回归单测），待 Windows 真机复测。
- **ID-80 「番茄钟极简进度光环」低干扰视觉角标**：已于 Batch 66（`b895f8e`）全链路落地（`whisker-render::scene::focus_ring` 暖琥珀/柔嫩绿极简进度弧、`runtime/helpers/render_overlays.rs` 直连 `World::pomodoro_status` 与勿扰/空闲静默门控、第 78 张基线 `focus-ring.png`），待 Windows 真机复测。
- **ID-77 「桌面情绪日记 / 每日心情贴纸卡」**：已于 Batch 66（`7e3f819`）全链路落地（`usage_summary/mood.rs` 4 档 30 天脱敏持久化与跨月/跨年 7 日微栏、右键「今日心情打卡」暖心回应与静默门控、接入陪伴周报与「我的猫咪」档案卡 `mood_week_bar`），待 Windows 真机复测。
- **ID-76 「桌面专注呼吸引导」60 秒极简放松卡片**：已于 Batch 65–67（`e03c484`、`b895f8e`、`39e0d39`、`7d7001b`）全链路落地（纯内核 4-4-4-4 状态机与 `sim-breathe`、柔和呼吸光环原语与第 77 张基线 `breathing-inhale.png`、实机 `World::breathing_snapshot` 直连及右键「专注呼吸放松」菜单与门控单测），待 Windows 真机复测。

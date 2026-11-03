# 创意与候选任务队列

> 记录开发与审查过程中冒出的产品、交互、动作、mod 生态与 AI 工程友好度想法。**本文件不是承诺的路线图**；成熟条目经评审后再排入 `docs/ROADMAP.md`。
>
> **字段约定**：优先级 `P1`（高价值/低阻力，优先排期）、`P2`（中期增强）、`P3`（远期探索）；工作量 `S`（≤1 天）、`M`（2–4 天）、`L`（1 周+）。高收益 `P1` 工程护栏可在 `R9d` 期间穿插前置落地，不必等到 `R12`。

## 动作、交互与陪伴体验

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-04 | 番茄钟陪伴模式 | P2 | M | `whisker-core::mind`、`voocat`；可选 25/5 或 50/10 专注计时，专注期自动切入低打扰安静态（偶发抬头或陪敲键盘），休息点伸懒腰并弹轻量提醒。 |
| ID-05 | 每日使用回顾小结 | P2 | M | `voocat::commands::usage`、`runtime::brain`；基于现有按天 JSONL 焦点记录，在傍晚或手动触发时生成一句有猫味的今日总结（无大模型时退回规则模板）。 |
| ID-07 | 多猫传染性打哈欠与伸懒腰 | P3 | S | `whisker-core::event::PeerCat`、`behavior::select`；`PeerCat` 附带精简动作枚举或“刚打哈欠”标记，同屏 600px 内同伴在 2–5s 内提高 `Yawn`/`Stretch` 概率。 |
| ID-31 | `Affect` 情绪全面联动行为权重与台词 | P2 | M | 承接 R9e 三元 `Affect` 接口，将 `fear`/`anger`/`joy` 接入行为权重调制、`FlavorReason` 情绪台词（如应激哈气、生闷气背对人、兴奋呼噜）与长期亲密度曲线。 |
| ID-36 | 开箱便签可编辑品种/年龄与趣味随机 | P3 | S | R9e 第一版「猫星寄出便签」以随机生成与清晰展示为主，后续可支持点击“换一张”或手动调整品种与年龄再开箱。 |
| ID-38 | 扑空（`Pounce`）重做或按需精简 | P3 | S | 纯姿态层已于 `a8f2ab0`（经 `ce13dde` 合入）重做为低伏扭屁股蓄力 → 四爪离地腾空伸展 → 落地压扁缓冲（`pounce.png`）；水平位移、明确目标及无目标自主权重/精简待后续按需推进。 |
| ID-39 | 真实猫行为写生细节库（如跳前上下点头测距） | P2 | S | 模仿真猫从高处跳下前通过头部上下微摆做视差测距等习性；因卡通猫头偏大，须收敛幅度与节奏。窗边微动作变体已由 `LedgeDangle` 重写（`bad82f4`，经 `9418608` 合入）兼顾，下跳蓄力视差测距已于 `1609b4a` 合入，其他真实猫习性细节待续。 |
| ID-40 | 响应与动作反馈丰富化计划（台词 ≥3 / 动作 ≥2 保底，支持 mod 叠加） | P1 | M | `crates/voocat/builtin/default-lines/init.lua`、`whisker-core::behavior`、`whisker-mod`；**① 文字响应丰富化**：每类状态/触发原因至少提供 **3 句或 3 组对话**（当前 `default-lines` 共 32 个台词池中有 21 个不足 3 句：基础 `lines` 13/21、时段 `phase_lines` 4/5、互动 `reactions` 4/6），并补齐「防连续重复」抽取与权重支持；**② 动作反馈丰富化**：每种交互/状态反馈设定至少 **2 种动作变体**作为保底最终目标（可由主行为、微动作组合或道具演出构成；当前 18 个主行为 + 11 个微动作，`care_behavior` 仅映射 `Stretch`；9 个 `PoseVariant` 静态姿态与快照已于 `a05606f`/`b794a00`/`aedc8c4` 前置落地，暂未接状态机）；**③ 可随 mod 补充**：新增内容须支持多 mod **池叠加（append）**而非仅先到覆盖，允许第三方/内置扩展包持续扩充台词池与动作反馈池（依赖 `ID-41` 池合并与内容包机制）。 |
| ID-42 | 表情系统（统一眼神、瞳孔、眉眼压迫与微表情驱动） | P1 | M | `whisker-core::{pose,gaze,behavior}`、`whisker-render::cat::head`；将现有分散的眼神转向、瞳孔缩放、`Emotion` 枚举与眼睑开合整合为统一的**层次化表情系统**：把「眼神」收编为表情系统的核心子通道，除眼珠转动与瞳孔大小变化外，补齐**眉毛/上眼睑压眼（如不满/专注/警惕斜压、委屈八字眉、好奇挑眉）、下眼睑上挤（开心眯笑/厌烦半睁）、胡须与耳位联动**等连续表情通道，支持与 `Affect`（`ID-31`）及动作状态自然叠乘。 |

## 记忆与大模型能力

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-09 | 长期记忆分级压缩 | P2 | M | `voocat::runtime::brain`；当记忆条目接近上限时，按时间/频次把琐碎条目合并为每周摘要并保留显式高权重事实，避免提示词膨胀或误删关键偏好。 |
| ID-10 | `Flavor` 钩子附带微上下文 `detail` | P2 | S | `whisker-core::mind`、`voocat::runtime::mods`；在 `SpeechCue` / `FlavorReason` 旁透传只读摘要（如当前前景软件类目、连续敲键盘分钟数、是否刚落地；**严禁**透传原始窗口标题与可执行文件路径），让 `default-lines` 与第三方 mod 写出更贴景的台词。 |

## Mod 生态与内容工具

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-13 | AI 辅助 mod 冒烟测试闭环 | P2 | M | `voocat::commands::mods`；扩展 `mod check` 增加 `--smoke` 选项：在隔离沙箱内模拟触发全部 10 个 `FlavorReason`、常见 `signal` 与定时器一次，报告报错、耗时与被拦截的越权调用。 |
| ID-41 | Mod 系统 v2 分层重构与编排（最大化扩展性） | P1 | L | `crates/whisker-mod`、`crates/voocat/src/runtime/mods.rs`、`docs/mod.schema.json`、`docs/MODS.md`；**保留** ADR-003/ADR-010 安全底座（一 mod 一 Lua VM、站在 Event/Effect 之外、四道资源闸、zip 原子导入与 `.disabled` 停用），升级编排与扩展面：**① 声明式内容层**（零脚本补充台词池/反应池/配色/花纹，支持 `append`/`replace` 模式、权重与最近不重复）；**② 多 mod 合成与编排**（清单新增 `api_version`、优先级 `priority`、`load_after`、冲突声明 `conflicts` 与能力标签，取代纯目录名字母序；台词/反馈池支持多 mod 合并抽样而非 `ModHost::on_speech` 首命中独占）；**③ 扩宽动作与反馈出口**（从 4 个 `Action` 扩展至受控主行为、微动作 `MicroId`、道具与反馈变体池，并衔接三档交互气泡与单次/每日定点提醒）；**④ 丰富上下文与生命周期**（快照补齐稳定英文行为键、`Affect` 情绪、档案品种/年龄/活泼度、地形与免打扰态；补充动作/微动作/气泡确认/聊天钩子、mod 私有持久化 KV 与用户配置项 Schema）；**⑤ 资产与表现扩展**（让 `voocat.read` 真正接入花纹、音效、道具贴图与 R12 声明式/序列帧形象包）。 |

## 工程质量、调试与 AI 协作友好度

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-14 | `voocat replay` 确定性事件录制与回放 | P2 | M | `voocat`、`whisker-core`；可选（默认关闭、脱敏）把 `Event` 序列与初始 `Snapshot`/种子录成 NDJSON，离线回放复现物理/状态机/隐私门控 bug；序列化 DTO 放 `voocat`（或可选 feature），守住 ADR-007 `whisker-core` 零依赖。 |
| ID-17 | `#[cfg(test)]` 确定性回放统计钩子 | P2 | S | `whisker-core::behavior`；在 `BehaviorState` 提供测试期计数快照（各主行为/微动作触发次数与 `Flavor` 命中率），让长时泊松分布与防乒乓测试直接断言而非反复解析日志。 |
| ID-21 | `voocat doctor --json` 一键脱敏排障快照 | P2 | S | `voocat::commands`、`crash.rs`；汇总 `status`、`mod list`、脱敏后 `settings`/`llm`（严禁输出 API key 与原文路径/标题）、最近日志与崩溃报告尾部及会话/DPI 信息，输出单行 JSON（或复用 `flate2` 打 zip），方便单 exe 用户（ADR-011）排障。 |
| ID-23 | 静态 SVG 地形诊断图导出 | P3 | S | `xtask` 或 `voocat` 调试命令；零新依赖输出叠加 `area`、`occluders`、`raw_l..raw_r`、`safe_l..safe_r`、`min_jump_y` 与 `area_bottom_limit` 的静态 SVG，快速排查顶空不足、未稳定、1px 遮挡或超出跳跃包络等原因。 |
| ID-34 | 窗后阴影可选固定中性灰或微亮描边 | P3 | S | R9d 改回固定暗影后，若纯黑窗口下仍希望隐约辨认猫影，可改为零采样的固定中性灰（如 `[124, 130, 140]` @ `0.30`）或单像素淡色轮廓，不引入屏幕回读。 |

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
- **ID-32 品种毛色图鉴、体型视觉缩放与年龄成长外观**：已在 `46ef1cb`（经 `6663b50` 合入）落地并扩展至 8/8 品种 + `age-senior` + 体型（新增 `crates/whisker-core/src/rig/physique.rs`、`crates/whisker-render/src/cat/coat.rs`、`breed_tests.rs` 及视觉快照基线，当前 42/42 快照通过，暂缓实机接线），待 Windows 真机复测。
- **ID-12 季节 / 节日示例 mod 配色包**：已在 `a8f2ab0`（经 `ce13dde` 合入）落地（新增 `examples/mods/winter-snow/` 与 `examples/mods/summer-soda/`，复用 `voocat.look` 8 色协议与 `speech` 钩子，在 `whisker-mod/src/host/gates.rs` 补齐 5 示例 mod 校验与排序覆盖/停用顺位测试），待 Windows 真机复测。
- **ID-03 昼夜节律与作息偏好**：已在 `580d827` 落地基础时段调制并于 `68a5cd8` 补齐腺苷睡眠压力曲线，待 Windows 真机复测。
- **ID-30 退出演出可选主题（猫窝 / 纸箱 / 任意门）**：已在 `1609b4a` 与 `68a5cd8` 落地（支持按时段/主题切换离场样式），待 Windows 真机复测。
- **ID-33 互动道具扩展包（饭碗、水碗、毛线球、猫抓板）**：已在 `1da20f9` 落地（复用 R9f `StageProp` 生命周期与三层渲染），待 Windows 真机复测。
- **ID-15 `xtask snapshots` 渲染视觉回归对比**：已在 `72113f5` 落地（批量渲染 42 组核心姿态/品种/道具/气泡基线 PNG 并校验零像素漂移）。

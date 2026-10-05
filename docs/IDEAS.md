# 创意与候选任务队列

> 记录开发与审查过程中冒出的产品、交互、动作、mod 生态与 AI 工程友好度想法。**本文件不是承诺的路线图**；成熟条目经评审后再排入 `docs/ROADMAP.md`。
>
> **字段约定**：优先级 `P1`（高价值/低阻力，优先排期）、`P2`（中期增强）、`P3`（远期探索）；工作量 `S`（≤1 天）、`M`（2–4 天）、`L`（1 周+）。高收益 `P1` 工程护栏可在 `R9d` 期间穿插前置落地，不必等到 `R12`。

## 动作、交互与陪伴体验

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-01 | 窗边垂腿 / 探爪微动作 | P1 | S | `whisker-core::behavior`；R9c 站在 `WindowTop` 时若距安全边 `<= 16px`，提高 `Detail` 槽位垂腿摇晃或低头张望微动作权重，增强“真的坐在窗口上”的实感。 |
| ID-02 | 扑空 / 高处摔落后尴尬理毛 | P1 | S | `whisker-core::behavior::select`；`Pounce` 结束或高落差 `Drop` 落地后短窗内（~10s）提高 `Groom(FacePaw)` 权重，还原真猫“假装无事发生”的经典反应。 |
| ID-03 | 昼夜节律与作息偏好 | P2 | M | `whisker-core::behavior`、`mind.rs`；按本地时段轻度调制 `awake_budget_ms`、打哈欠频率与 `default-lines` 问候语气（深夜更易犯困、清晨更活泼），保持 `MonoMs`/`UnixMs` 边界清晰。 |
| ID-04 | 番茄钟陪伴模式 | P2 | M | `whisker-core::mind`、`voocat`；可选 25/5 或 50/10 专注计时，专注期自动切入低打扰安静态（偶发抬头或陪敲键盘），休息点伸懒腰并弹轻量提醒。 |
| ID-05 | 每日使用回顾小结 | P2 | M | `voocat::commands::usage`、`runtime::brain`；基于现有按天 JSONL 焦点记录，在傍晚或手动触发时生成一句有猫味的今日总结（无大模型时退回规则模板）。 |
| ID-06 | 按输入活跃度缩放 `KeyboardMash` 与 `HindLeg` 停顿 | P2 | S | `behavior/micro_specs.rs`、`micro_poses.rs`；当前 `keyboard_mash_mod` 仅在 `activity > 0.75` 二段跳变，可改为平滑缩放并让 `GroomPause` 在 `HindLeg` 下略微下放后腿，避免像定格。 |
| ID-07 | 多猫传染性打哈欠与伸懒腰 | P3 | S | `whisker-core::event::PeerCat`、`behavior::select`；`PeerCat` 附带精简动作枚举或“刚打哈欠”标记，同屏 600px 内同伴在 2–5s 内提高 `Yawn`/`Stretch` 概率。 |
| ID-08 | 桌面内联快捷聊天栏 | P2 | M | `whisker-platform-win`、`voocat::runtime`；复用开箱第三幕的无框可聚焦原生输入浮窗（不嵌 WebView），双击猫或托盘快捷键呼出单行输入框直聊，免切命令行。 |
| ID-29 | 鼠标绕猫转圈触发头晕 | P2 | S | `whisker-core::behavior`、`gaze`、`whisker-render::cat::fx`、`default-lines`；近距持续检测光标相对头部中心的有向累计转角（带滑窗衰减与冷却，全屏 `Quiet`/隐私捂眼/睡眠/物理态与远端光标不触发），超阈值后触发短暂 `dizzy` 晕眩反应（歪头轻晃、头顶晕眩特效与可选 `Flavor` 台词），并与 `docs/ACTION_SYSTEM.md` §2.B 规划中的「剧烈甩动反应」共用同一套晕眩状态；后续形象包扩展时归为**可选增强项**，未实现的形象包自动降级。 |

## 记忆与大模型能力

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-09 | 长期记忆分级压缩 | P2 | M | `voocat::runtime::brain`；当记忆条目接近上限时，按时间/频次把琐碎条目合并为每周摘要并保留显式高权重事实，避免提示词膨胀或误删关键偏好。 |
| ID-10 | `Flavor` 钩子附带微上下文 `detail` | P2 | S | `whisker-core::mind`、`voocat::runtime::mods`；在 `SpeechCue` / `FlavorReason` 旁透传只读摘要（如当前前景软件类目、连续敲键盘分钟数、是否刚落地；**严禁**透传原始窗口标题与可执行文件路径），让 `default-lines` 与第三方 mod 写出更贴景的台词。 |

## Mod 生态与内容工具

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-11 | `voocat mod init` 脚手架与清单校验 Schema | P1 | S | `voocat::commands::mods`、`docs/MODS.md`；一键生成含 `mod.toml`、`init.lua`（带注释模板）的最小 mod 目录，并导出 `mod.toml` JSON Schema 方便编辑器与 AI 编写。 |
| ID-12 | 季节 / 节日示例 mod 配色包 | P3 | S | `examples/mods/`；新增 1–2 个轻量纯配色 + 台词样例（如冬日雪猫、夏日橘汽水），验证多 mod 叠加与覆盖顺序。 |
| ID-13 | AI 辅助 mod 冒烟测试闭环 | P2 | M | `voocat::commands::mods`；扩展 `mod check` 增加 `--smoke` 选项：在隔离沙箱内模拟触发全部 10 个 `FlavorReason`、常见 `signal` 与定时器一次，报告报错、耗时与被拦截的越权调用。 |

## 工程质量、调试与 AI 协作友好度

| 编号 | 想法 | 优先级 | 工作量 | 涉及模块 / 说明 |
|---|---|---|---|---|
| ID-14 | `voocat replay` 确定性事件录制与回放 | P2 | M | `voocat`、`whisker-core`；可选（默认关闭、脱敏）把 `Event` 序列与初始 `Snapshot`/种子录成 NDJSON，离线回放复现物理/状态机/隐私门控 bug；序列化 DTO 放 `voocat`（或可选 feature），守住 ADR-007 `whisker-core` 零依赖。 |
| ID-15 | `xtask snapshots` 渲染视觉回归对比 | P1 | M | `crates/xtask`、`voocat render`；批量渲染核心姿态与气泡条带，对比基线 PNG 的像素差异并输出 diff 掩码图，快速捕捉 IK/骨骼/转身/裁剪回归。 |
| ID-16 | `xtask lint` 架构红线与文档新鲜度检查 | P1 | M | `crates/xtask`；静态检查 `whisker-core` 零非预期依赖与无 `std::fs`/`std::time::Instant`（放行 `logging.rs` 与 `#[cfg(test)]`）、`AGENTS.md` 路由表与“改 A 必改 B”引用路径是否存在、文档体积提示偏差、`docs/ROADMAP.md` 状态词白名单（仅 `未开始`/`进行中`/`完成`/`已复审`）。 |
| ID-17 | `#[cfg(test)]` 确定性回放统计钩子 | P2 | S | `whisker-core::behavior`；在 `BehaviorState` 提供测试期计数快照（各主行为/微动作触发次数与 `Flavor` 命中率），让长时泊松分布与防乒乓测试直接断言而非反复解析日志。 |
| ID-18 | `render --pose` 复用内核采样器与多帧条带 | P1 | S | `voocat::commands::render`、`whisker-core::behavior`；最小前置先用跨 crate 单测锚定关键字段（`dangle`、`body_squash`、`hind_antenna`、`tongue_out`、`leg_lift`，误差 `< 1e-3`），再暴露薄采样入口消除手工复制公式漂移，并支持 `--pose ... --frames N` 输出动作条带。 |
| ID-19 | `sim-drag --hold-ms` 与 `sim-micro` 注入命令 | P1 | S | `voocat::runtime::control`、`commands::control`；让 `sim-drag` 可保持悬空指定时长（便于 Windows 真机截图验 `Held` 与 `ScruffStruggle`），新增 `sim-micro <id>` 强制触发单个微动作。 |
| ID-20 | `voocat render` 非透明包围盒与裁切自动诊断 | P1 | S | `voocat::commands::render`、`whisker-render::frame`；增加 `--json` 统计输出（扫描已渲染 RGBA 像素，零新依赖），报告非透明包围盒、四边留白像素（`= 0` 标裁切）、有效占比及气泡/猫体区重叠标志，无须基线图即可自动发现裁切或空白帧。 |
| ID-21 | `voocat doctor --json` 一键脱敏排障快照 | P2 | S | `voocat::commands`、`crash.rs`；汇总 `status`、`mod list`、脱敏后 `settings`/`llm`（严禁输出 API key 与原文路径/标题）、最近日志与崩溃报告尾部及会话/DPI 信息，输出单行 JSON（或复用 `flate2` 打 zip），方便单 exe 用户（ADR-011）排障。 |
| ID-22 | `voocat dump-terrain` 脱敏桌面地形快照录制 | P2 | S | `voocat::commands`、`whisker-core::terrain`；把 `visible_windows()` 输出脱敏（去掉 `title` 与完整路径，仅留 `id/pid/rect/minimized/fullscreen/category`）连同 `monitor.work` 与 DPI 导出为兼容 `sim-windows` 的 JSON fixture，把 Electron/UWP/多屏/画中画等真机差异沉淀为离线回归测试。 |
| ID-23 | 静态 SVG 地形诊断图导出 | P3 | S | `xtask` 或 `voocat` 调试命令；零新依赖输出叠加 `area`、`occluders`、`raw_l..raw_r`、`safe_l..safe_r`、`min_jump_y` 与 `area_bottom_limit` 的静态 SVG，快速排查顶空不足、未稳定、1px 遮挡或超出跳跃包络等原因。 |
| ID-24 | `JumpRejectReason` 结构化拒绝原因 | P1 | S | `whisker-core::behavior::jump`、`voocat::runtime::control`；将 `request_jump` 返回的静态中文错误字符串替换为无分配枚举 `JumpRejectReason`（如 `PhysicalActive`/`SupportLost`/`Onboard`/`PrivacyCover`/`NoTarget`/`NoArc`/`EnvelopeOut`），`Display` 保持中文并让 `sim-jump --json` 与回归测试可稳定机器断言。 |
| ID-25 | 随窗平移轻度惯性稳身微姿 | P2 | S | `whisker-core::world::terrain`、`behavior`；当猫站在窗顶随窗平移（`dx != 0` 且在 400px 护栏内）时，向 `RigBlender` 或 `BehaviorState` 注入极轻的反向倾身与翘尾平衡脉冲（按 `scale` 归一化且上限克制），让“踩在移动窗口上稳住身子”更有灵动感而不触发 `Held`。 |
| ID-26 | `sim-windows --file <path>` 加载地形 JSON fixture | P1 | S | `voocat::commands::control`；远端 Windows 经 `scripts/dev.sh run` 跨 bash → SSH → PowerShell → Win32 传参时内联多窗口 JSON 极易踩引号转义坑。为 `sim-windows` 增加 `--file`（支持 `-` 读 stdin，沿用 64 KiB 上限，零运行时与管道协议改动），搭配 `scripts/dev.sh put` 与 `ID-22`（`dump-terrain`）一键回放真实桌面快照。 |
| ID-27 | CLI ↔ 控制协议双向契约与全局标志防冲突测试 | P1 | S | `voocat::cli`、`commands::control`、`runtime::control::parse`；用静态单测验证任意子命令选项均不与全局 `--json` 冲突、`USAGE` 覆盖全部 `dispatch` 子命令、且每个控制命令至少通过一次 `parse()` 往返校验，根治手写分叉。 |
| ID-28 | 确定性种子化状态机不变量 Fuzz 测试 | P1 | S | `whisker-core`（`#[cfg(test)]` 零依赖）；固定种子随机交错投递 `WindowTracked`、`Windows`、任务栏增高/缩短与 DPI `Layout`、`PasswordFocus`、`Menu`、倒退 `MonoMs` 与 `Tick`，每拍统一断言非物理/非开箱态不滞空、宽限期内 `Walk.target` 不被原地改写、隐私态不发意外 `Effect::Speak`、`platforms.len() <= 64`。 |

## 已吸收（留档参考）

- **`pending_flavor` 绑定来源动作**（源自 R9b 二轮独立审查）：已在 `b309626` 直接落地为 `Option<(Behavior, SpeechCue)>`，切动作或过期后自动失效。

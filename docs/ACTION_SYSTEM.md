# 动作系统设计

> 本文定义 VooCat 的统一动作与行为架构，融合并细化 `docs/ROADMAP.md` 中 R9b（US-16/17/18，**已实现**），并为 `docs/TERRAIN_AND_JUMP.md`（R9c，**已实现**）与后续交互动作提供统一底座。要改动作语义先改这里，再改 `docs/ROADMAP.md` 与代码。
>
> **阅读导航**：§1 现状与原则 · §2 全景场景与需求 · §3 典型动作流程 · §4 底层动作架构 · §5 调度、概率与仲裁 · §6 关键取舍与边界 · §7 R9b 对齐与迁移计划 · §8 不变量与验证矩阵

## 1. 现状诊断与设计原则

基于 `main`（`76453f4`，`audit/robustness` 已合入，已拆分 `behavior/step.rs` 并统一 `crate::xorshift64`）现状：

- **连贯性已统一，但上层决策分散**：`Pose -> RigPose -> RigBlender`（`rig/blender.rs`）已通过临界/欠阻尼弹簧惯性混合实现任意姿态切换与头→躯干→尾错峰转身；但 10 个 `Behavior` 的属性（帧率、朝向归属、基础姿势、时长、冷却、退出条件）散落在 `behavior.rs` 的多处 `match` 中。
- **单态兼职与僵尸字段**：`Behavior::Chase` 靠 `peer_target.is_some()` 兼职追鼠标与追同伴；`BehaviorState` 挂着十余个仅特定状态有效的 `Option` 与布尔标记（如 `walking_to_nest`、`walk_to`、`peer_head`），切换时易漏清。
- **两套“动作”分裂**：`Event::Action(stats::Action)`（`Eat`/`Drink`/`Play`/`Snack`/`Pet`/`Stretch`）只改数值；右键菜单走 `World::react` 额外加一次 `apply_impulse` 与说话，但除 `Stretch` 外均无对应动画状态。
- **无权重调度、无真正中间动作**：`BehaviorState` 只随机抽等待时长，不按概率抽动作；`stats::Personality`（`lively`/`affectionate`/`curious`/`chill`，25.0–90.0）尚未接入任何行为参数；坐姿竖腿舔毛（`is_grooming`）与尾尖抽动/抖耳/抬头瞟屏均为固定周期函数而非随机插曲。
- **打断无契约**：`BehaviorState::perform`（供 `Mind`、LLM、mod 调用）无视当前状态直接 `enter`，只靠 `World` 拦截捂眼与开箱。
- **拖拽与下落游离在行为层外**：`dragging`、`fall_target_y`（旧 `DROP_OFFSET_Y = 44.0`，已在 R9b 废弃）、`landing_fx_ms` 写在 `world.rs` 与 `world/pose.rs` 的硬编码分支里。
- **双轨平滑与双入口步进**：`World::tick` 仍计算旧的指数平滑 `smoothed_pose`，但 `RigPose::from_pose` 实际输入未平滑的 `target`；`behavior.tick` 在 `Event::Observe` 推进，而 `fall_target_y` 在 `Event::Tick` 推进。

### 核心设计原则

1. **连贯性继续留在骨骼层**：不维护 $O(N^2)$ 的“A→B 过渡动画表”，所有主动作与微动作只输出目标 `Pose`，跨站/坐/趴与中途打断的连续性统一交给 `RigBlender` 弹簧惯性。
2. **数据与逻辑轻度分离**：用静态、零堆分配的 `BehaviorSpec` 声明共性元数据，用类型安全的 `ActionPayload` 消除僵尸字段，用 Rust 纯函数写姿态曲线（保持编译期检查与零外部依赖，遵循 ADR-001/002/007）。
3. **主行为 + 过程微动作两层模型**：用 `MicroAction` 承载抖耳、打喷嚏、挣扎、梦中抽爪等过程插曲，避免扁平状态爆炸。
4. **严格确定性与帧率无关**：内核保持零 OS 依赖；所有时长、冷却、门控只用 `MonoMs`（单拍 `dt` 钳制 `<= 250ms`），`UnixMs` 仅用于提取本地小时等时间语义；随机触发使用帧率无关的泊松竞争公式，30/60/120/144fps 统计一致。
5. **不越过既有边界**：mod 仍站在 Event/Effect 之外，默认台词仍归内置 mod `default-lines`（ADR-010）；`OnboardState` 与 `EyeCover` 保持独立，不强塞进日常行为池。
6. **默认低打扰**：平时陪伴为主，远端光标只动眼睛；全屏视频/游戏与密码框场景下自动收敛动作与发言。

## 2. 全景场景与需求

状态标注：`已有`（R9b 前既有）、`R9b`（已实现）、`R9c`（跳跃与窗口地形，已实现）、`规划`（架构预留、后续增量）、`不做`（明确非目标）。

### A. 自主日常与生理节律

| 场景 | 期望表现与核心要求 | 阶段 |
|---|---|---|
| 待机姿演变 | 刚停下 `Stand`，静待约 5s 后自然转为 `Sit`；极长时间无打扰或安静模式下可偶发 `Lie` | 已有（站→坐）/ 规划（趴） |
| 自主散步 | 受 `WanderFrequency`（`Off` / 默认 `Rare` 45–90s / `Normal` 9–16s）控制，不与敲键盘周期互相拖慢 | 已有 |
| 困倦与睡眠周期 | 疲劳 ≥ 70 或清醒满预算（4–8min）→ 偶发打哈欠 `Yawn` → 走回窝 → `Sleep`（6–12min，或 ≥20s 且疲劳 < 8）→ 醒来 `Yawn`（可选）→ `Stretch` → `Idle` | 已有（缺 `Yawn`）/ R9b |
| 自主理毛 `Groom` | 从 `Idle` 硬编码周期迁出；空闲、睡醒或饭后按权重触发，支持抹脸舔爪与竖腿舔毛两种样式，期间锁定朝向不跟光标转 | R9b |
| 日常活物小细节 | 抖耳 `ear_twitch`、打喷嚏 `sneeze`、踩滑 `stumble`、回头盯尾巴 `tail_glance`、梦中抽爪 `dream_kick`、舔毛突然愣住 `groom_pause` | R9b |
| 时段氛围微调 | 深夜（23:00–05:00）略增犯困与打哈欠权重、降低散步欲望；清晨醒来更易伸懒腰 | 规划 |
| 饥渴讨食 | 饥饿 ≥ 70 或口渴 ≥ 75 时由 `Mind` 喊人（已有）；同时降低主动追逐/跳窗欲望，后续可配轻微垂耳/抬头张望 | 已有（喊人）/ R9b（降权） |

### B. 键鼠与直接物理互动

| 场景 | 期望表现与核心要求 | 阶段 |
|---|---|---|
| 远端/路过光标 | 超出 220 逻辑 px 或停留不足 1200ms 时只由 `Gaze` 动眼，不转身、不涨追逐兴趣 | 已有 |
| 近端停留互动 | 220 逻辑 px 内、越过 36px 中心死区、停留满 1200ms 后错峰转身（1500ms 冷却）；快速晃动（> 140 逻辑 px/s）涨兴趣 → `Watch` → `ChaseCursor` → `Pounce` | 已有 |
| 扑空/扑后收尾 | `Pounce` 结束清零兴趣与停留，避免立刻二次追逐；后续可区分靠近命中与扑空歪头 | 已有 / 规划 |
| 拎颈拖拽 `Held` | 左键拖动进入一等主行为 `Held`：后颈悬空、四肢微蜷、随窗口加速度轻晃；不渲染人手；允许打断任意日常态（含 `Sleep`） | R9b |
| 被拎过程插曲 | 拎起 0.6s+ 偶发 `scruff_struggle`（抓挠蹬腿扭身）；0.8s+ 偶发 `held_curl`（乖乖缩团）；受开心/疲劳/性格调制 | R9b |
| 剧烈甩动反应 | 拖拽加速度持续超阈值时提高挣扎权重或短暂炸毛/晕眩微动作 | 规划 |
| 松手放下 `Drop` | 进入 `Drop` 受重力落到支撑面（R9b 为 `floor_y`，R9c 为下方最近平台），触地压扁缓冲 + 扬尘；高落差或挣扎后偶发 `dropped` 台词 | R9b / R9c |
| 照顾互动短动作 | 右键菜单或 LLM/mod 的喂食/喂水/零食/玩耍/摸头：在改数值与说话之外，映射到独立短动作（`Eat`/`Drink`/`Petted`/`Snack`） | 规划（R9b 保留冲量并预留映射） |
| 轻戳摸头 / 连续狂点 | 区分短按点击（无明显位移）与拖拽：单点触发摸头呼噜；短时间连续狂点触发烦躁微动作或小幅躲开 | 规划 |

### C. 电脑上下文与环境感知

| 场景 | 期望表现与核心要求 | 阶段 |
|---|---|---|
| 陪打敲键盘 | 活跃度 > 0.3 累计 6s、冷却 90s → `Type`（14s）；主人高频敲击时偶发 `keyboard_mash` 与抬头瞟屏 | 已有 / R9b（`keyboard_mash`） |
| 输密码隐私捂眼 | 前台为密码框且未睡着时停下当前活动、双爪捂眼、暂停注视与气泡；失焦偷瞄 0.9s 后放爪 0.26s；睡着不叫醒 | 已有 |
| 全屏低打扰 `Quiet` | `Perception::has_fullscreen()` 为真（全屏视频/游戏）时，抑制自主散步、追鼠标、跳窗与 `Flavor` 台词，仅保留呼吸/眨眼/轻抖耳与犯困睡眠 | R9b（门控）/ R9c（禁跳窗） |
| 久坐/喝水提醒 | `Mind` 发出提醒时唤醒睡猫并触发配套动作（久坐 `Stretch`、喝水未来 `Drink`）；说话期间抑制 `wants_sleep` 防第二拍睡回 | 已有 |
| 离开/回来/午晚饭 | `Signal::Returned` / `Resumed` / `Morning` 触发问候，后续可伴随一次短 `Greet`/`Yawn` | 已有（说话）/ 规划 |
| 锁屏/断开/休眠 | 暂停主动行为与注视扫视；唤醒时按 `CatchUp` 补算离线睡眠数值（上限 8h），`dt` 钳制防瞬移 | 已有 |
| 阅读/会议静默 | `Category::Reading` 或 `Media` 时降低敲键盘与散步权重；会议期间静默 | 规划 |

### D. 桌面空间与窗口地形

| 场景 | 期望表现与核心要求 | 阶段 |
|---|---|---|
| 窗顶漫步与蹲守 | 把可见非遮挡窗口顶边识别为单向支撑平台，猫可在其上站/坐/走/睡 | R9c |
| 上跳/跨跳/下跳 | `Walk` 到起跳点 → `Jump`（蓄力→抛物线→落地缓冲）→ 落到目标窗顶或地面 | R9c |
| 随窗移动与踩空 | 所在窗口平移时同步带猫走；窗口关闭/最小化/被盖/移出顶边后短暂宽限 → `Drop` | R9c |
| 拖放吸附 | 拖到窗口上方松手直接落在该窗顶，而非半空悬停或直落底边 | R9c |
| 躲窗后探头（US-9） | 藏在窗口背后边缘只探出头与前爪（需渲染裁剪或 Z 序控制，见 `TERRAIN_AND_JUMP.md` §9） | 规划（R9d） |

### E. 多猫社交

| 场景 | 期望表现与核心要求 | 阶段 |
|---|---|---|
| 发现→对看→追近→蹭蹭 | 同屏 900 逻辑 px 内发现同伴 → `Greet`（1.6s）→ 够近 `Nuzzle`（2.2s），否则 `ChasePeer` → `Nuzzle`，25s 冷却 | 已有（R9b 拆分 `ChasePeer`） |
| 目标中途消失 | 同伴退出、跨屏或被拖到不可达高度 → 干净回退 `Idle` + 冷却 | 已有 |
| 伴睡不打扰 / 打哈欠传染 | 广播同伴行为标签（扩展 `PeerCat`），同伴在 `Sleep` 时不触发 `Nuzzle`；近处同伴 `Yawn` 时提高自身 `Yawn` 权重 | 规划 |

### F. 情绪、性格与数值调制

- 复用 `stats::Personality` 的 4 个既有维度（`lively`、`affectionate`、`curious`、`chill`，范围 25–90，持久化于 `profile.json`），**不新增性格字段**。
- 过胖（`weight > 70`）略降走动/追逐权重与速度；疲惫（`fatigue > 55`）降低追逐/玩耍权重、提升 `Yawn` 权重；高开心提升 `tail_glance` 与 `held_curl` 权重；低开心提升 `scruff_struggle` 权重。

### G. 外部驱动与边界异常

- **外部驱动**：`Mind`、LLM 工具、Lua mod（`voocat.act`）统一提交 `ActionRequest`，受 `external_allowed` 与当前动作 `InterruptPolicy` 约束，不再无条件硬覆写。
- **开箱独占**：`OnboardState` 存在期间冻结 `Behavior`、`MicroRunner` 与 `Mind`，结束后 `reset()` 并进入 `Idle`。
- **帧率与跳帧**：12–144fps 下微动作触发率一致；`dt_ms >= 250ms` 钳制步长且 `RigBlender` 直接贴合防拖影；`MonoMs` 倒退视作 `dt = 0`。
- **并发事件与防刷屏**：同帧出现 `DragStart` + `PasswordFocus` + `Perform` 时按确定性优先级仲裁；`Flavor` 台词不顶掉气泡、不唤醒睡猫、不走 LLM，且带独立与全局冷却。
- **不做（Non-Goals）**：不做完整刚体物理引擎；不做 JSON/YAML 关键帧动画编辑器；不做 Lua 60fps 帧回调；不做音频引擎；不做屏幕像素采集。

## 3. 典型动作流程

### 流程 1：自主困倦与睡眠周期

```text
Idle --[wants_sleep]--> Plan[Yawn?, WalkTo(nest, Sleep), Sleep]
  ├─ Yawn (1.4s, 仅概率触发或 fatigue>=75 时插入)
  ├─ WalkTo(nest) ──[到窝且仍 wants_sleep]──▶ Sleep [+ ear_twitch / dream_kick]
  │                └─[途中说话导致 !wants_sleep]──▶ Idle（说完后重新起意）
  └─ Sleep ──[睡满 6-12min 或 ≥20s 且 fatigue<8]──▶ Plan[Yawn?, Stretch] ──▶ Idle
```

- 说话或菜单喂食/摸头调用 `wake` 时：若处于 `Sleep`，中断并切回 `Idle`（气泡挂着期间 `wants_sleep = false`，防止下一拍立刻睡回）。
- 若醒来时 `password_focus == true`，`sync_password_cover` 在 `Stretch` 之前立即接管为捂眼。

### 流程 2：光标逗弄与捕猎

```text
远端/路过 ──▶ 仅 Gaze 动眼（不转身、不涨 interest）
近端 ≤220px 且停留 ≥1200ms:
  ├─ 越过 36px 死区 ──▶ Anim 错峰转身（1500ms 冷却）
  └─ 速度 >140px/s ──▶ interest 上涨
        ├─ >0.25 ──▶ Watch (≤5s) [+ ear_twitch]
        └─ ≥1.0  ──▶ ChaseCursor (≤7s) [+ stumble]
                        ├─ 头距 ≤52px ──▶ Pounce (0.8s: 蓄力→腾空→缓冲) ──▶ 清 interest ──▶ Idle
                        └─ 超时 ────────▶ 清 interest ──────────────────────▶ Idle
```

### 流程 3：拎颈拖拽与放下（R9b 核心）

```text
任意日常态 (含 Sleep/Walk/Pounce/Chase/Jump)
  ──[DragStart, Physical]──▶ 清空当前 Plan ──▶ Held
      ├─ 0.6s+ 竞争槽: scruff_struggle (抓挠蹬腿, 偶发 held_struggle)
      ├─ 0.8s+ 竞争槽: held_curl (乖乖缩团, 偶发 held_calm)
      └─ DragDelta 驱动位置，world_accel 注入 RigBlender 欠阻尼布娃娃摆荡
  ──[DragEnd]──▶ Drop
      ├─ 空中 (距支撑面 > round(4*s)): 重力下落（R9b 到 floor_y，R9c 到下方最近平台）
      └─ 触地: apply_impulse + 触发 World::landing_fx_ms(950ms) + 压扁缓冲(180ms, 偶发 dropped) ──▶ Idle
```

- **与 `PasswordFocus` 交互**：用户必须随时能拖走置顶窗口。捂眼期间 `DragStart` 仍进入 `Held` 并暂停捂眼渲染；松手 `Drop` 落回地面进入 `Idle` 后若仍在密码框，`sync_password_cover` 立即补回捂眼。`Held | Drop | Jump` 途中焦点进密码框仅记录 `perception.password_focus`，绝不中断 `CaptureMouse` 或滞空。R9b 须同步改四处：（1）`cover.set_password_focus` 的 `sleeping` 扩展为 `suppressed = sleeping || held || dropping || jumping`，且在 `suppressed` 为真时对 `Peeking`/`Lowering` 同样忽略重新抬爪回 `Covering`；（2）`world/helpers.rs::sync_password_cover` 守卫改为 `!matches!(..., Sleep | Held | Drop | Jump)`；（3）`world/pose.rs::pose` 在 `Held | Drop | Jump` 全程（含 `Drop` 180ms 落地缓冲）屏蔽 `cover` 姿态渲染；（4）`cover.is_active()` 绝不阻塞 `Held | Drop | Jump` 的物理推进（见 §5.2）。

### 流程 4：外部照顾与工具触发（`stats::Action` / `Event::Perform`）

```text
右键菜单 / LLM / mod
  ├─ 数值效果: stats.apply(action) 立即结算（不因动作忙而丢数值）
  └─ 表现请求: ActionRequest { behavior, source, expires_at = now.0.saturating_add(2000) }
        ├─ 当前允许打断 ──▶ 立即 enter(behavior)
        ├─ 当前正在 Pounce/Jump/Drop 等不可打断短态 ──▶ 写入单槽 pending（仅保留最新 1 条）
        └─ 当前为 Held/Onboard/Privacy ──▶ 仅给轻冲量/忽略表现（R9b 保持兼容）
```

### 流程 5：专注伴随与全屏低打扰

```text
active_ms ≥ 6s 且 Type 冷却(90s)已过 且 !Quiet ──▶ Type (14s) [+ keyboard_mash] ──▶ Idle
任意时刻 has_fullscreen() == true ──▶ AmbientPolicy::Quiet
  ├─ 禁止新触发: Walk(散步) / ChaseCursor / Watch / Type / Jump / Flavor 台词
  ├─ 正在 ChaseCursor/Watch ──▶ 优雅回 Idle（不打断 Held/Drop/Sleep）
  └─ 保留: 呼吸、眨眼、低频 ear_twitch、犯困回窝 Sleep、Urgent 提醒（按原有 Mind 规则）
```

### 流程 6：多猫社交（拆掉 `Chase` 兼职）

```text
Idle --[冷却已过 & 同屏 900px 内最近 peer]--> Greet(Peer { id, head }) (1.6s)
  ├─ 够近 (within_nuzzle_range) ──▶ Nuzzle(Peer) (2.2s, 进态加一次 Action::Pet) ──▶ Idle + 25s 冷却
  ├─ 较远 ──▶ ChasePeer(Peer) (≤7s, 追至侧方 148px)
  │             ├─ 够近 ──▶ Nuzzle(Peer) ──▶ Idle + 25s 冷却
  │             └─ 贴边仍够不到 / 超时 / 同伴消失 ──▶ Idle + 25s 冷却
  └─ 同伴消失 ──▶ Idle
```

### 流程 7：隐私捂眼抢占

`EyeCover` 保持为独立正交层，不纳入 `Behavior` 枚举：非 `Sleep`、`Held`、`Drop`、`Jump` 时，收到 `PasswordFocus(true)` 触发 `behavior.stop_for_privacy(now)`（清空 `Plan`、`pending`、`interest`、`bubble`，退回 `Idle`），并暂停自主调度与 `Mind`；失焦后走 `Covering -> Peeking (0.9s) -> Lowering (0.26s) -> Off`，回到 `Off` 后恢复调度。

## 4. 底层动作系统架构

### 4.1 五层管线

```text
[L0 模式门控]   Onboard(独占) · EyeCover(隐私覆盖) · SessionAway · AmbientPolicy(Normal/Quiet)
      │ 约束可见候选与冻结开关
      ▼
[L1 主行为层]   ActionRunner ──▶ ActiveAction(Behavior + ActionPayload) + ActionPlan(≤4步)
      │ 提供宿主 id / 已播时长 / 占用通道
      ▼
[L2 微动作层]   MicroRunner  ──▶ detail_slot + expressive_slot (泊松竞争 + 三段包络)
      │ 局部叠加 / 局部覆写 Pose
      ▼
[L3 并行子系统] Anim(呼吸/眨眼/转身门控) · Gaze(分段注视 + 覆盖接口) · SpeechGate(台词节流)
      │ 合成目标 Pose -> Pose::sanitized()
      ▼
[L4 骨骼混合层] RigPose::from_pose(&target) ──▶ RigBlender(弹簧惯性 + 错峰转身 + 冲量)
```

### 4.2 L1：主行为枚举、静态规格与负载

保留 `Behavior` 作为公开枚举名（减少对 `Event::Perform`、`World::behavior()` 与 `voocat` 的破坏性重命名），将其拆分为干净的语义值：

- **既有（10 个，其中 `Chase` 拆分）**：`Sleep`、`Idle`、`Walk`、`Watch`、`ChaseCursor`、`ChasePeer`、`Pounce`、`Type`、`Stretch`、`Greet`、`Nuzzle`（注：拆分后为 11 个；`ChaseCursor` 与 `ChasePeer` 的 `label()` 可区分或保持 `"追鼠标"` / `"追同伴"`）。
- **R9b 新增（4 个）**：`Held`、`Drop`、`Groom`、`Yawn`。
- **R9c 新增（1 个，已实现）**：`Jump`（含 `Anticipation`/`Flight`/`Landing` 三阶段，见 `TERRAIN_AND_JUMP.md`）。
- **后续预留**：`Eat`、`Drink`、`Petted`、`Peek`（US-9）。

静态规格表（纯 `const`，零堆分配，全部实现 `pub const fn spec(self) -> &'static BehaviorSpec`）：

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Ambient = 10,  // Idle, Walk(散步), Groom, Yawn
    Routine = 20,  // Type, Sleep, Walk(回窝)
    Social = 30,   // Greet, ChasePeer, Nuzzle
    Reactive = 40, // Watch, ChaseCursor, Pounce, 外部 Perform
    Physical = 50, // Held, Drop, Jump(飞行段不可被常规态抢占)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptPolicy {
    Always,        // 任意请求可切（如 Idle）
    HigherOnly,    // 仅严格更高优先级可打断（需过 min_commit_ms）
    SameOrHigher,  // 同级或更高可打断（需过 min_commit_ms）
    PhysicalOnly,  // 仅 Physical/隐私抢占可打断（如 Pounce）
    HeldOnly,      // 仅 DragStart 可打断（如 Drop；Held 自身仅由 DragEnd 结束）
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocomotionMode { Stationary, Grounded, Airborne, Dragged }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadingOwner { AnimCursor, Action, Locked }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportReq { Any, GroundedOnly, AirborneOnly }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameRateTier { Full60, Idle30, Sleep12 }

/// 身体通道位掩码，用 u16 零依赖封装（不使用 bitflags crate，遵循零外部依赖约束）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChannelMask(pub u16);
// BODY=1<<0, HEAD=1<<1, EARS=1<<2, EYES=1<<3, TAIL=1<<4,
// PAWS=1<<5, HIND=1<<6, PROP=1<<7, GAZE=1<<8

pub struct BehaviorSpec {
    pub id: Behavior,
    pub label: &'static str,
    pub priority: Priority,
    pub interrupt: InterruptPolicy,
    pub min_commit_ms: u64,
    pub locomotion: LocomotionMode,
    pub heading: HeadingOwner,
    pub support: SupportReq,
    pub frame_rate: FrameRateTier,
    pub busy_channels: ChannelMask, // 主动作硬占用，微动作若与这些通道做 Override 则跳过
    pub cooldown_ms: u64,
    pub external_allowed: bool,     // Event::Perform 白名单
    pub allow_in_quiet: bool,       // 全屏低打扰模式下是否允许新启动
}
```

**类型安全负载与固定容量计划**（彻底消灭 `BehaviorState` 上的散落 `Option`）：

```rust
#[derive(Debug, Clone)]
pub enum ActionPayload {
    None,
    /// `WalkPurpose`: `Wander` | `Nest` | `JumpApproach`（R9c 后接 `Jump` 步骤）。
    Walk { target: Point, purpose: WalkPurpose },
    Peer { id: String, last_head: Point },
    Groom { style: GroomStyle },          // FacePaw | HindLeg
    /// 起始时刻统一复用于 `ActiveAction::started`（由 `last_mono` 单调填值，不重复存 `grabbed_at`）。
    Held { struggled: bool },
    /// `vx`/`vy` 单位为物理像素/秒（`win_vel * scale`）；`landing_ms` 仅控 180ms 压扁缓冲，`World::landing_fx_ms` 另独立跑 950ms 扬尘渐隐。
    Drop { vx: f32, vy: f32, start_y: i32, from_struggle: bool, landing_ms: Option<u64>, impact: f32 },
    Jump(JumpState), // R9c 已实现
}

#[derive(Debug, Clone)]
pub struct ActiveAction {
    pub behavior: Behavior,
    pub started: Option<MonoMs>, // DragStart 等无 MonoMs 事件在首拍前可为 None，首次 step_actions 补填
    pub deadline: Option<MonoMs>,
    pub phase: f32,
    pub on_fail: StepFail,       // 出队后仍保留，供 Failed 分支决定 Abort 或 Skip
    pub payload: ActionPayload,
}
// 静态 const BehaviorSpec 之外提供运行时辅助：effective_priority()、can_start_in_quiet()、requires_support()。

pub const MAX_PLAN_STEPS: usize = 4;

#[derive(Debug, Clone)]
pub struct PlanStep {
    pub behavior: Behavior,
    pub payload: ActionPayload,
    pub on_fail: StepFail, // Abort | Skip
}
// ActionPlan 使用 [Option<PlanStep>; MAX_PLAN_STEPS] + head/len，零堆分配；push 满 4 步返回 false 拒绝入队（不 panic、不静默覆盖）。
```

**典型 `BehaviorSpec` 核心属性速查表**：

| 行为 | 优先级 | 打断策略 | 移动态 | 朝向归属 | 支撑要求 | 外部触发 | 安静模式可启 |
|---|---|---|---|---|---|---|---|
| `Idle` | Ambient | Always | Stationary | AnimCursor | GroundedOnly | 否 | 是 |
| `Walk`（散步/回窝） | Ambient（回窝覆写为 Routine） | SameOrHigher | Grounded | Action | GroundedOnly | 否 | 仅回窝 |
| `Groom` | Ambient | HigherOnly (min 800ms) | Stationary | Locked | GroundedOnly | 是 | 是 |
| `Yawn` | Ambient | HigherOnly (min 400ms) | Stationary | Locked | GroundedOnly | 是 | 是 |
| `Stretch` | Routine | HigherOnly (min 500ms) | Stationary | Locked | GroundedOnly | 是 | 是 |
| `Type` | Routine | HigherOnly (min 1500ms) | Stationary | Locked | GroundedOnly | 是 | 否 |
| `Sleep` | Routine | HigherOnly（`wake` 另走显式入口） | Stationary | Locked | GroundedOnly | 否 | 是 |
| `Greet` | Social | HigherOnly (min 400ms) | Stationary | Action | GroundedOnly | 否 | 否 |
| `ChasePeer` | Social | HigherOnly (min 400ms) | Grounded | Action | GroundedOnly | 否 | 否 |
| `Nuzzle` | Social | HigherOnly (min 600ms) | Stationary | Action | GroundedOnly | 否 | 否 |
| `Watch` | Reactive | SameOrHigher (min 300ms) | Stationary | AnimCursor | GroundedOnly | 是 | 否 |
| `ChaseCursor` | Reactive | PhysicalOnly（超时/失目标自退） | Grounded | Action | GroundedOnly | 否 | 否 |
| `Pounce` | Reactive | PhysicalOnly | Stationary | Locked | GroundedOnly | 是 | 否 |
| `Jump`（R9c） | Physical | HeldOnly（蓄力段目标丢失自退） | Airborne | Action | Any | 否 | 否 |
| `Held` | Physical | HeldOnly（仅 `DragEnd` 退出） | Dragged | Locked | Any | 否 | 是 |
| `Drop` | Physical | HeldOnly（落地或 `DragStart` 接住退出） | Airborne | Locked | Any | 否 | 是 |

### 4.3 L2：双槽位过程微动作层（`MicroRunner`）

把微动作分为两组、对应**两个独立槽位**，避免高频轻细节（抖耳朵）挡住或打断显著插曲（打喷嚏、挣扎）：

- `detail_slot`（`MicroGroup::Detail`）：`ear_twitch`（全局冷却 1.2s）。
- `expressive_slot`（`MicroGroup::Expressive`）：`scruff_struggle`、`held_curl`、`sneeze`、`stumble`、`tail_glance`、`dream_kick`、`keyboard_mash`、`groom_pause`（全局冷却 4.0s；`Held` 下的 `scruff_struggle`/`held_curl` 使用较短组冷却 1.8s，避免刚拎起太久无反应）。

两槽位同时激活时，新微动作必须满足 `(new.channels & other_slot.channels) == 0`，保证不会互相写花同一部位（例如 `groom_pause` 占 `EYES|PAWS|HEAD` 时，`ear_twitch` 仍可占 `EARS`）。

```rust
#[derive(Debug, Clone, Copy)]
pub struct Envelope {
    pub attack_ms: u32,
    pub hold_ms: u32,
    pub release_ms: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct SpeechCue {
    pub reason: FlavorReason,
    pub chance: f32,          // 0.0..=1.0
    pub cooldown_ms: u64,     // 同类 90_000..=180_000
}

pub struct MicroSpec {
    pub id: MicroId,
    pub group: MicroGroup,
    pub hosts: BehaviorMask,        // u32 位掩码
    pub min_host_elapsed_ms: u64,
    pub channels: ChannelMask,
    pub base_rate_per_sec: f32,     // λ，泊松基准触发率
    pub cooldown_ms: u64,           // 独立冷却
    pub envelope: Envelope,         // 权重 w: 0 -> 1 -> 1 -> 0
    pub blend: BlendMode,           // Additive | Override
    pub speech: Option<SpeechCue>,
    pub allow_in_quiet: bool,
}
```

- **宿主切换处理**：当 `ActiveAction.behavior` 改变且不在活跃 `MicroAction` 的 `hosts` 中时，该槽位立即清除（因为 L4 的 `RigBlender` 会在数帧内通过弹簧平滑吸收骨骼变化，无需额外保留过期状态；若涉及 `eye_open` 等离散字段，则由新主动作立刻接管，避免“落地后还停在愣住”）。
- **包络推进**：每拍按 `elapsed_ms` 计算 `w in [0.0, 1.0]`（`attack` 线性升、`hold` 保持 1、`release` 线性降），`apply(elapsed_ms, w, &mut pose)` 全部在 `Pose::sanitized()` 之前执行。

**R9b 内置 9 个 `MicroAction` 清单（从原 `ROADMAP.md` 迁入并对齐 `MicroSpec`）**：

| ID | 槽位 | 宿主主行为 | 姿态叠加表现 | 伴随台词 |
|---|---|---|---|---|
| `scruff_struggle` | Expressive | `Held`（≥0.6s） | 飞机耳后折、前爪伸开高频抓挠空气、后腿蹬踹、身体扭动、轻微腮红 | 较高概率 `held_struggle` |
| `held_curl` | Expressive | `Held`（≥0.8s） | 四肢收紧团起、尾巴卷到身前、半眯眼或睁大圆眼不动 | 低概率 `held_calm` |
| `ear_twitch` | Detail | `Idle`, `Watch`, `Walk`, `Sleep` | 单侧或双侧耳朵快速弹动 2 下（约 0.25s） | 无 |
| `sneeze` | Expressive | `Idle`, `Walk`, `Groom`（刚醒或走动偶发） | 吸气仰头闭眼（0.25s）→ 猛低头压扁甩头（0.2s）→ 晃头恢复（0.35s） | 约 25% `sneeze` |
| `stumble` | Expressive | `Walk`, `ChaseCursor`, `ChasePeer` | 突然前倾压扁、四腿节奏错半拍、尾巴上翘找平衡（约 0.45s） | 偶发 `stumble` |
| `tail_glance` | Expressive | `Idle` | 头往后拧盯住尾尖、尾巴配合晃一下（约 1.0s） | 极低概率 `tail_glance` |
| `dream_kick` | Expressive | `Sleep`（中段随机，≥30s） | 闭眼不唤醒，前爪/后腿或尾尖小幅抽动两下（约 0.7s） | 无 |
| `keyboard_mash` | Expressive | `Type` | 敲键盘频率翻倍、双爪同时拍打、头跟着左右晃（约 1.2s） | 偶发 `type_mash` |
| `groom_pause` | Expressive | `Groom`（中段随机，≥2s） | 举着前爪停在半空、瞪大圆眼盯向一侧呆住 1s 后继续舔 | 极低概率 `groom_pause` |

### 4.4 L3：并行子系统与 `SpeechGate`

- **`Gaze` 统一接管**：在 `BehaviorState` 上提供 `gaze_override(&self, now: MonoMs) -> GazeOverride`，在 `MicroRunner` 上提供 `gaze_override(&self, facing_left: bool, hind_antenna: f32) -> Option<GazeOverride>`（`Auto` / `LockCursor` / `Point(Point)` / `Fixed(f32, f32)` / `Suppress`），取代 `gaze.rs` 里对 `Behavior::Sleep`/`Type`/`Chase`/`Pounce` 的硬编码 `match`。`Greet`/`ChasePeer`/`Nuzzle` 经 `Point(peer.head)` 复用，`tail_glance`、`groom_pause` 与 `Groom(HindLeg)` 经 `Fixed` 临时定向视线。
- **`SpeechGate`（遵守 ADR-010）**：
  - 在 `mind::Reason` 新增 `Flavor(FlavorReason)`，对应 `default-lines/init.lua` 的 10 个 key：`held_calm`、`held_struggle`、`dropped`、`sneeze`、`stumble`、`tail_glance`、`type_mash`、`groom_pause`、`groom`、`yawn`。
  - `Reason::speak_tier(&self) -> SpeakTier` 返回 `Urgent`（饿渴/手动提醒）、`Reaction`（问候/回来/久坐/喝水/摸头）或 `Flavor`（动作插曲）。
  - `Flavor` 发射闸门（全部满足才发 `Effect::Speak`）：当前无可见气泡 + 主人在场（`Presence::Active | Idle`，非锁屏/离开/断开） + 非 `Sleep` + 非 `cover.is_active()` + 非 `password_focus` + 非 `onboard` + 非 `Quiet` + 命中 `chance` + 通过该 `FlavorReason` 独立冷却（90–180s）与全局 `Flavor` 冷却（45s）。
  - 运行时 `driver.rs` 执行 `Effect::Speak` 时，若 `reason.speak_tier() == SpeakTier::Flavor`：**不调用 `brain.ask`（不送 LLM）**，仅交给 mod `speech` 钩子，**丢弃该钩子返回的全部副作用意图（如 `Say`/`Act`/`Remember`/`SetReminder`）**，并跳过 `MOD_REWRITE_MIN_MS`（5000ms）下限；调用钩子前后均经 `can_show_flavor` 确认无可见气泡、非睡眠、非捂眼、非密码框焦点且非开箱。
  - **内置随机台词池（归属 `crates/voocat/builtin/default-lines/init.lua`，原 `ROADMAP.md` 无损迁入）**：
    - `held_calm`：「唔……命运的后颈皮。」「带我去哪呀？」「失重了喵……」「轻点拎，我重着呢。」
    - `held_struggle`：「放开我！我自己会走！」「别拎脖子呀，挠你哦！」「哈——不许动手动脚！」「放我下来，要炸毛了！」
    - `dropped`（高处落下或挣扎后落地偶发）：「安全着陆。」「吓死猫了，脚终于沾地了。」「哼，下次不许这么拎。」
    - `sneeze`：「阿嚏！谁在念叨我？」「哈啾——鼻子痒痒的。」
    - `stumble`：「哇差点滑倒！」「这地板是不是太滑了……」
    - `tail_glance`：「咦，尾巴怎么自己动？」「抓到你了……啊是我的尾巴。」
    - `type_mash`：「看我的无影爪！」「这段代码我来帮你敲！」
    - `groom_pause`：「……刚才是不是有虫子飞过去？」「等等，刚才想到件事……算了忘了。」
    - `groom`（开始理毛时极低频）：「自己打理一下毛毛。」「刚吃完得擦擦脸。」
    - `yawn`（打哈欠时极低频）：「哈啊——有点困了……」「眼皮打架了喵。」
- **冷却账本（`CooldownBook`）**：全部使用定长数组与标量（`action_ready`、`action_completed`、`micro_ready`、`micro_group_ready`、`flavor_ready`、`flavor_global_ready`、`peer_ready`），零 `HashMap`、O(1) 访问、永不无界增长。

### 4.5 L4：消除双轨平滑

- `RigBlender` 已是渲染唯一输入（`voocat/src/runtime/driver.rs` 调 `world.rig_pose(now)`）。
- R9b 中移除 `World::smoothed_pose` 与 `world/helpers.rs::smooth_pose`，让 `World::pose(now)` 直接返回 `self.raw_pose(now).sanitized()`（若有单测依赖平滑帧则改断言 `World::rig_pose`）。移除时须在覆写 `self.last_tick_at = Some(now)` 前保留独立 `prev_tick_at: Option<MonoMs>`（`MonoMs` 倒退时不回写，开箱切换同步重置），确保 `landing_fx_ms`、`world_accel`、`rig_blender` 与 `POSE_SNAP_GAP_MS` 的 `dt_ms` 计算不受影响。

## 5. 调度、概率与仲裁

### 5.1 单一推进点（解决 `Observe` / `Tick` 分裂）

实际运行时（`runtime/helpers.rs`）在每次 `tick_due` 时连续送入 `Event::Observe { mono, .. }` 与 `Event::Tick { now: mono }`；但部分单元测试只送其一。统一约定：

- `ActionRunner` 维护 `last_step_at: Option<MonoMs>`；仅当 `last_step_at.is_none_or(|p| mono >= p)` 时才更新 `last_step_at`（`MonoMs` 倒退视作 `dt = 0` 且不回写）。`Event::Observe` 更新 `perception` 与 `stats`，再调用 `world.step_actions(mono)`，最后运行 `mind.observe`；若同拍 `mind.observe` 产出了 `Effect::Speak`，则抑制本拍 `Flavor` 的 `Effect::Speak`。
- `Event::Tick` 更新 `onboard`、`cover`、`anim`、`gaze`，若 `mono > last_step_at` 也调用 `world.step_actions(mono)`；同 `mono` 时 `dt = 0` 自动跳过。`Event::Menu`/`Perform`/`PasswordFocus`/`WindowTracked`/`OnboardStart` 抵达时及外部调用 `World::note_mono` 时单调推进 `last_mono = last_mono.max(Some(now))`（不补跑 `step_actions`），避免菜单久开后 `DragStart` 拿滞后时刻虚增 `Held` 已播时长。
- 步长分级：`awake_ms`/`active_ms`/`wander_idle_ms` 延续 `min(dt_ms, 5000)`（保持现有大步长测试节奏）；移动、兴趣、停留与 `MicroRunner` 使用 `min(dt_ms, 250)`。`scale` 归一化统一为 `if s.is_finite() && s > 0.0 { s.clamp(0.25, 16.0) } else { 1.0 }`（统一 `world/events.rs` 与 `world.rs` 的缩放归一化，并补齐 `anim.rs`/`behavior.rs` 缺失的 `0.25` 下限）。

### 5.2 同帧仲裁顺序（每拍严格按序执行）

1. **强制物理与系统事件**（`DragStart`/`DragEnd` 在 `World::handle` 收到时即刻生效，不等待下一拍）：
   - `Onboard` 活跃 → 直接返回（跳过 `ActionRunner` 与 `MicroRunner`）。
   - `DragStart` → 若当前非 `Held`，经 `clear_queue()` 清空 `ActionPlan` 与 `pending`、进入 `Held`（`started = last_mono`）。
   - `DragEnd` → 若当前为 `Held`，进入 `Drop`（`vy = (win_vel[1] * scale).clamp(0.0, 650.0 * scale)` 物理像素/秒，保留 `from_struggle`）。
   - `PasswordFocus(true)`（且 `!matches!(current, Sleep | Held | Drop | Jump)`）→ `stop_for_privacy`，退回 `Idle`（`Drop`/`Jump` 落地回 `Idle` 后立刻补捂眼）。
   - `SupportLost`（R9c，支撑消失且宽限期过）→ 若 `current.requires_support()`（含所有 `GroundedOnly` 与 `Jump::Anticipation`），清空 `Plan`、进入 `Drop`。
   - 若 `cover.is_active() || (password_focus && is_physical())`：当 `current` 为 `Held | Drop | Jump` 时**继续执行步骤 3 物理推进**（跳过 `MicroRunner` 与步骤 2/4/5）；其余态在 `cover.is_active()` 时直接返回（不冻结 `Sleep` 自然醒来，醒来当拍立即补捂眼）。
2. **外部/待办请求**：检查 `Event::Perform`（有效优先级 `Reactive`）与未过期单槽 `pending_request`（TTL `saturating_add(2000)`）。若当前为 `Held | Drop | Jump` 直接忽略；若当前为 `Sleep` 且 `spec.external_allowed`，先调 `wake()` 再校验切换与默认 `ActionPayload`；否则需满足 `spec.external_allowed && can_interrupt(current, Reactive)`，因 `PhysicalOnly` / `min_commit_ms` 暂不可切时写入 `pending_request`（保留最新 1 条）。
3. **推进当前动作**：执行 `tick_active(mono, dt, ctx)`，返回：
   - `Continue`：继续当前动作；同时按需推进位置并（非捂眼时）运行 `MicroRunner`。
   - `Done`：从 `ActionPlan` 弹出下一步（校验 `can_start`，如 `Sleep::can_start()` 必查 `wants_sleep`；失败按 `StepFail::Skip` 或 `Abort`）；计划空则调用 `select_next()`。
   - `Failed`：按 `ActiveAction::on_fail` 处理，或直接 `select_next()`。
4. **运行中抢占检查**（**严格限定**当前属于 `{Idle, Walk(Wander), Watch}` 且已过 `min_commit_ms`；`Sleep` 仅由显式 `wake()`/`DragStart`/`SupportLost` 退出，绝不被同伴或光标打断；`Walk(Nest)`/`Type`/`Stretch`/社交态不参与此步；每条分支均须过 `can_interrupt(current, target_priority)`）：
   - `wants_sleep`（`!speaking && (fatigue >= 70 || awake_ms >= awake_budget_ms)`）→ 若当前 `ActionPlan` 尾部不是 `Sleep`，生成 `Plan[Yawn?, Walk(Nest), Sleep]`。
   - `interest >= 1.0 && input_available && !quiet` → 切 `ChaseCursor`。
   - `interest > 0.25 && input_available && !quiet`（且当前非 `Watch`）→ 切 `Watch`。
   - `peer_cooldown` 已过且发现 900px 内同伴（且 `!quiet`）→ 切 `Greet`。
5. **`select_next()`（从 `Idle` 或计划结束时触发）**：
   - 先执行步骤 4 的硬门控（`Sleep` 计划 > `ChaseCursor` > `Watch` > `Greet` > 活跃敲键盘 `Type`）。
   - 否则在自主日常候选池（`Walk(散步)`、`Groom`、`Yawn`、`Jump`(R9c)、继续 `Idle`）中，过滤 `can_start()` 与冷却后，计算加权得分并用 `behavior_rng` 抽样：
     $$\text{score}(a) = \text{base}(a) \times f_{\text{personality}}(a) \times f_{\text{needs}}(a) \times f_{\text{context}}(a) \times f_{\text{variety}}(a)$$
   - `f_variety`：若 `a` 与上一次非 `Idle` 动作相同且距今 `< 60s`，乘 `0.35`，防止反复抽到同一个动作。
   - 若 `WanderFrequency == Off`，`Walk(散步)` 与自主 `Jump` 权重强制为 `0.0`（保留 `Walk(回窝)` 与拖放/踩空 `Drop`）。

### 5.3 独立 RNG 流与精确泊松微动作采样

复用 `crate::xorshift64`（`whisker-core/src/lib.rs`），从实例 `seed` 按 **`(seed ^ CONST) | 1`**（先异或再 `| 1` 防归零）派生独立流，避开既有常量（`Anim`: `seed | 1`、`Gaze`: `0x517C_C1B7_2722_0A95`、`Behavior`: `0x9E37_79B9_7F4A_7C15`、`Personality`: `0xA076_1D64_78BD_642F`）：`behavior_rng`、`micro_rng`、`gaze_rng`、`anim_rng`。

对于 `MicroRunner` 的每个槽位，收集所有满足 `hosts`、`min_host_elapsed_ms`、`channels` 不冲突、独立冷却与组冷却已过、`allow_in_quiet` 的候选 $\{m_1, \dots, m_k\}$，各自计算调制后速率 $\lambda_i = \text{base\_rate}_i \times f_{\text{mod}}(i)$（钳制 `>= 0.0`、有限数）：

- 总速率 $\Lambda = \sum_{i=1}^k \lambda_i$（用 `f64` 累计防精度丢失）。
- 单拍触发概率（用 `exp_m1` 避免高帧率极小 `dt` 下舍入消去）：
  $$P_{\text{fire}} = -\operatorname{expm1}(-\Lambda \cdot \Delta t_{\text{sec}})$$
- 先抽 `u1 = (rng.next() >> 11) as f64 / (1u64 << 53) as f64`（严格落在 `[0, 1)`），仅当 `u1 < P_fire` 时再抽 `u2 = u1_next * Λ` 按 $\lambda_i$ 比例选出 $m_i$（累计末项若因浮点舍入出现 `u2 >= sum`，兜底返回最后一个候选）。
- 依据竞争泊松过程叠加定理，该算法**严格帧率无关**且**与候选遍历顺序无关**。

### 5.4 `Personality` 与 `Needs` 调制规则（R9b 温和基线）

将每个性格维度归一化为 $z(v) = \operatorname{clamp}((v - 50.0) / 50.0, -1.0, 1.0)$。分项钳制：`f_personality` 钳制在 `[0.5, 1.8]`，`f_needs` 钳制在 `[0.3, 2.0]`，总乘积 `f_mod` 钳制在 `[0.25, 3.0]`，既保留表内全部调制系数又不致饿死行为：

| 目标行为 / 微动作 | `Personality` 调制 | `Needs` / 上下文调制 |
|---|---|---|
| `Walk`（散步） / `Jump`（R9c） | `1.0 + 0.45*lively - 0.35*chill` | `fatigue > 60` × `0.4`；`weight > 70` × `0.7` |
| `Groom` | `1.0 + 0.25*chill` | 刚完成 `Sleep`/`Eat`/`Drop` 后 60s 内 × `1.8` |
| `Yawn` | `1.0 + 0.35*chill - 0.20*lively` | `fatigue >= 50` 线性增至 × `1.8` |
| `scruff_struggle` | `1.0 + 0.45*lively - 0.35*affectionate - 0.25*chill` | `happiness < 40` 或 `fatigue > 65` × `1.6`；刚摸头 60s 内 × `0.3` |
| `held_curl` | `1.0 + 0.45*affectionate + 0.35*chill - 0.25*lively` | `happiness >= 70` × `1.5` |
| `tail_glance` | `1.0 + 0.40*curious + 0.25*lively` | `happiness < 40` × `0.3` |
| `stumble` | `1.0 + 0.20*lively` | `ChaseCursor`/`ChasePeer` 下 × `2.0`；`weight > 70` × `1.3` |
| `keyboard_mash` | `1.0 + 0.35*lively` | `perception.activity > 0.75` × `2.0` |
| `ChaseCursor` / `Jump`（R9c） | `1.0 + 0.30*lively` | `hunger >= 70` 或 `thirst >= 75` × `0.6` |

### 5.5 统一 `stats::Action` 与 `Behavior` 的映射

在 `world/events.rs` 中保留 `Event::Action`（`stats.apply`）与 `Event::Menu`（`World::react`：数值 + 冲量 + 说话）的既有语义，并维护两个 `Option<MonoMs>`（初始 `None`，避免 `MonoMs(0)` 导致启动前 60s 误判）：`last_pet_at`（在 `Event::Menu`/`Action` 的 `Action::Pet` 与 `Nuzzle` 进态写入，取 `Menu.now` 或 `last_mono`）与 `last_eat_at`（在 `Action::Eat`/`Snack` 写入，供 `Groom` 60s 加权使用）。同时新增薄映射 `care_behavior(action)`：

- `Action::Stretch` → `Some(Behavior::Stretch)`（已有）
- `Action::Eat` / `Drink` / `Snack` / `Play` / `Pet` → R9b 先返回 `None`（菜单路径沿用 `apply_impulse`），待后续补齐对应姿态与道具后再改为 `Some(Behavior::Eat)` 等，无需改调度器。

## 6. 关键取舍与边界

1. **不做完整行为树（BT）或 GOAP**：当前与可预见未来只有 ~15–20 个主动作，4 步 `ActionPlan` + 5 档 `Priority` + 竞争加权池已覆盖全部复合流程；代码量不到完整 BT 的三分之一，也无需维护动态树节点生命周期。
2. **不把 `OnboardState` 与 `EyeCover` 并入 `Behavior`**：开箱是一次性带 Win32 输入窗的强编排流程，隐私捂眼是安全边界；独立存放最利于审计（例如保证密码框期间绝不发声、不敲键盘、不泄露）。
3. **不把 Lua mod 放进 60fps 帧循环**：严格守住 ADR-010。mod 未来扩展动作的方式是：（a）通过 `voocat.act` 触发已登记的 `external_allowed` 行为名（R9b 可扩展 `groom`、`yawn`）；（b）通过 `speech` 钩子定制 `FlavorReason` 台词；（c）后续如需自定义动作，走数据化参数声明而非每帧回调 Lua。
4. **R9b `Drop` 落点决策（解决与现状 `DROP_OFFSET_Y = 44.0` 的冲突）**：现有 `world.rs` 松手后仅下落 `44` 逻辑像素并停在半空，这与 R9b 验收（"自然回落到当前屏地面线"）及 R9c 窗顶落点矛盾。**统一决策**：R9b 废弃 `DROP_OFFSET_Y = 44.0`，`Drop` 一律落到当前屏 `floor_y`（R9c 扩展为“下方最近平台，含 `WorkFloor`”）；距地面 `<= round(4.0 * s)` 时直接进入落地缓冲（与 `TERRAIN_AND_JUMP.md` §6 对齐）。
5. **不做道具淡入淡出与复杂表情混合（第一版）**：`prop`、`emotion` 继续在 `RigBlender` 中瞬切；若后续视觉需要，再在 `Pose` 加 `prop_alpha: f32`。
6. **不升级 `profile.json` 格式**：`ActionRunner`、`MicroRunner` 与 `CooldownBook` 均为纯内存瞬态，重启后从 `Idle` 起步（位置、窝、数值、性格、记忆、提醒照旧恢复）。
7. **不破坏 `mod` 现状与 `status --json`**：`voocat.state().behavior` 继续输出 `Behavior::label()` 中文名（`R9b` 仅新增 `"被拎起"`、`"下落"`、`"理毛"`、`"打哈欠"`，并将 `ChaseCursor`/`ChasePeer` 分别标为 `"追鼠标"`/`"追同伴"`）。

## 7. R9b 对齐与实现拆分

### 目标模块布局（`crates/whisker-core/src/behavior/`，单文件控制在仓库约定的 700 行上限内）

```text
behavior.rs             // 模块入口、公开 re-export、Behavior 枚举与帧推进总入口
behavior/spec.rs        // BehaviorSpec、Priority、InterruptPolicy、ChannelMask、const 静态表
behavior/state.rs       // ActionRunner、ActiveAction、ActionPayload、ActionPlan、CooldownBook
behavior/select.rs      // 仲裁逻辑、select_next 与 wander 集成
behavior/modulate.rs    // Personality 与 Needs 权重/速率调制
behavior/step.rs        // 各主动作逐拍推进（Walk/ChaseCursor/ChasePeer/Groom/Yawn 等）
behavior/physical.rs    // Held/Drop 物理拖拽、释放初速度、贴地吸附与隐私期间物理步进（空中重力与缓冲推进在 drop.rs::tick_drop）
behavior/drop.rs        // Drop 空中重力积分、水平阻尼、单向窗顶连续扫描吸附与 180ms 落地缓冲
behavior/jump.rs        // Jump 1-hop 规划、蓄力/飞行/落地三阶段推进与中途中断转 Drop
behavior/jump_arc.rs    // Jump 精确保顶点抛物线求解与 4 槽 LRU 防往返记录
behavior/poses.rs       // 主动作 Pose 曲线（含 FacePaw/HindLeg 舔毛、Yawn、Held、Drop）
behavior/micro.rs       // MicroId、MicroRunner（双槽位泊松竞争与包络）
behavior/micro_specs.rs // 9 个微动作的静态 MicroSpec 表与编译期索引校验
behavior/micro_poses.rs // 9 个微动作的 Pose 叠加与覆写曲线
behavior/wander.rs      // WanderFrequency 与落点抽样
behavior/geom.rs        // 几何、缩放归一化、局部视线翻转与亚像素步进辅助
behavior/tests.rs       // 主行为与调度单元测试
behavior/micro_tests.rs // 微动作、泊松帧率无关性、性格分布与审查回归测试
```

> **实现状态**：R9b 四步实现与 R9c 跳跃/地形扩展均已完成并通过独立审查修复（验收记录见 `docs/ROADMAP.md`）。

### 建议 R9b 分步提交（每步可独立编译过 `dev.sh check`）

1. **R9b-1（底座重构，零视觉回归）**：引入 `spec.rs`、`state.rs`、`CooldownBook`、`ActionPlan`、拆分 `ChaseCursor`/`ChasePeer`、统一 `GazeOverride`（`gaze.rs`）、同步 `voocat/src/runtime/context.rs::behavior_text` 与 `behavior/tests.rs`、收敛 `Observe`/`Tick` 单一 `step_actions`、移除 `smoothed_pose`（保留 `prev_tick_at`）。
2. **R9b-2（物理主态 `Held`/`Drop` 与 `Groom`/`Yawn`）**：把拖拽悬空/坠落迁入 `Held`/`Drop`（落到 `floor_y`，同步更新 `world/tests.rs` 原 `DROP_OFFSET_Y` 断言，保留 `World::landing_fx_ms` 950ms）、更新 `sync_password_cover`/`set_password_focus`/`world/pose.rs` 与 `context.rs::behavior_text`、迁出 `Groom`、新增 `Yawn`。
3. **R9b-3（`MicroRunner` 与 9 个内置微动作）**：实现双槽位精确泊松采样与三段包络，接通 `Personality`/`Needs` 调制，落地 R9b 表中全部 9 个微动作。
4. **R9b-4（`Flavor` 台词与 `default-lines`）**：在 `mind::Reason` 增加 `Flavor(FlavorReason)` 与 `SpeakTier`、`SpeechGate` 冷却、同步 `context.rs::situation` 与 `mods.rs::reason_detail`、`driver.rs` 跳过 LLM 并丢弃 `Flavor` 钩子全部副作用意图（如 `Say`/`Act`/`Remember`/`SetReminder`），在 `crates/voocat/builtin/default-lines/init.lua` 补齐 10 组随机台词；补 `voocat render --pose held|struggle|groom|yawn` （`sim-micro` 未在此轮落地，已延后至 `docs/IDEAS.md` `ID-19`）。

## 8. 关键不变量与验证矩阵

| 编号 | 不变量 / 验证项 | 验证方式 |
|---|---|---|
| INV-A1 | **帧率无关性**：同一 `seed` 在 16ms(60fps)、33ms(30fps)、8ms(120fps) 下回放 30 分钟，每个 `MicroAction` 触发次数偏差在统计容差内 | `whisker-core` headless 单元测试 |
| INV-A2 | **无双倍步进**：同 `mono` 先 `Observe` 再 `Tick`，`Walk`/`Drop` 位移与仅送一次 `Observe` 完全一致 | `world` 单元测试 |
| INV-A3 | **时间安全**：`dt_ms >= 250` 不产生瞬移或微动作连发；`MonoMs` 倒退视作 `dt = 0` 且不回写；全部 `deadline`/冷却只用 `MonoMs` + `saturating_add` | 单元测试 + 代码审查 |
| INV-A4 | **零僵尸字段**：任意切换或打断离开 `Walk`/`Greet`/`ChasePeer`/`Held`/`Drop` 后，旧 `ActionPayload` 自动随枚举替换销毁 | 类型系统保证 + 切换测试 |
| INV-A5 | **通道互斥**：`detail_slot` 与 `expressive_slot` 永不占用重叠的 `ChannelMask`；`MicroAction` 不越界写非 `hosts` 宿主 | 单元测试 + `spec` 静态校验测试 |
| INV-A6 | **拖拽与隐私安全**：捂眼时可拖走（不卡死 `CaptureMouse`），松手落地后仍在密码框立刻补捂眼；拖拽中聚焦密码框不提前松手；睡猫遇密码框不叫醒 | `world` 单元测试 |
| INV-A7 | **`Flavor` 不刷屏、不叫醒、不走 LLM**：气泡被占时不覆盖；`Sleep` 不唤醒；90–180s 同类与 45s 全局冷却生效；`Brain::fake` 收到 0 次 `Flavor` 请求 | `world` + `voocat` 集成测试 |
| INV-A8 | **性格与数值差异**：极端高/低 `lively`/`affectionate`/`happiness` 下 `scruff_struggle` 与 `held_curl` 触发率呈显著单调差异；`f_personality ∈ [0.5, 1.8]`、`f_needs ∈ [0.3, 2.0]`、`f_mod ∈ [0.25, 3.0]` | 离线回放单元测试 |
| INV-A9 | **全屏低打扰**：`has_fullscreen() == true` 时不启动散步/追逐/盯鼠标/敲键盘/`Flavor` | 单元测试 |
| INV-A10 | **数值健壮性**：所有输出 `Pose` 过 `sanitized()`；`NaN`/`Inf` 权重与速率被归零；`ActionPlan` 与 `CooldownBook` 零无界增长 | 单元测试 + `voocat bench` |

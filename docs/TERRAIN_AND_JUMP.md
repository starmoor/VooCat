# 跳跃与窗口地形互动设计

> 本文定义 VooCat 的桌面窗口地形识别、平台跳跃与随窗同行方案，对应 `docs/ROADMAP.md` 中 **R9c**（US-19），并预留 **R9d**（US-9 躲窗后探头）的演进接口。所有状态机、仲裁与骨骼混合均建立在 `docs/ACTION_SYSTEM.md` 之上，不另起一套平行引擎。

**阅读导航**：§1 定位与非目标 · §2 精确坐标契约 · §3 平台与地形管线 · §4 双速跟踪与随窗同行 · §5 跳跃规划与精确物理 · §6 拖放吸附规则 · §7 多屏、DPI 与配置 · §8 跨 crate 接口增量 · §9 US-9 预留（R9d） · §10 风险、未实测与验证矩阵

## 1. 定位、原则与非目标

1. **复用 `ACTION_SYSTEM.md` 底座**：仅新增 `Behavior::Jump`（`Priority::Physical`、`LocomotionMode::Airborne`）与 `ActionPayload::Jump(JumpState)`，复现 `ActionPlan`（`Walk(JumpApproach) -> Jump`）、`SupportReq`、`SupportLost -> Drop`、`WanderFrequency` 与 `AmbientPolicy::Quiet`。
2. **第一版采用单向平台（One-Way Platform）**：只把可见顶层窗口的**上边缘**建模为可站立/可着陆的水平支撑段。向上跳跃可从窗口下方穿过，仅向下运动（`Drop` 或 `Jump` 落点）才与平台发生承接。
3. **保持 `192×288` 整窗与 `WS_EX_TOPMOST`**：不改宠物窗口尺寸与 Z 序，不引入额外 Win32 钩子，不改变点击穿透与 `WS_EX_NOACTIVATE` 契约。
4. **明确非目标（R9c 不做）**：
   - 不做实心墙、窗口左右侧壁/底边碰撞或 2D 刚体物理引擎。
   - 不做跨显示器跳跃（跨屏仅通过拖拽 `DragDelta`）。
   - 不做多跳寻路（A* / BFS）；仅做 **1-hop 单跳**，复杂阶梯靠猫的自然随机游走逐步到达。
   - 不降低宠物窗口 Z 序；US-9 躲到窗口后面探头推迟到 R9d（见 §9）。
   - 不在 R9c 做“蹲在窗口侧边爬梯子”或“扒在窗口下沿荡秋千”。

## 2. 精确坐标契约

所有平台与轨迹计算都在**物理像素**（虚拟桌面坐标系，与 `Event::Layout`、`Event::Windows`、`Effect::MoveWindow` 一致）中进行，逻辑常量统一乘以归一化缩放因子：

```rust
pub fn norm_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale.max(0.25) } else { 1.0 }
}
```

### 2.1 窗口画布与脚底基准

来源于 `crates/whisker-core/src/pose.rs`（`SCENE_SIZE = (192.0, 288.0)`、`CAT_TOP = 96.0`）与 `rig.rs`（`GROUND = 150.0`）：

| 常量 | 逻辑像素 | 物理像素换算 | 含义 |
|---|---|---|---|
| `SCENE_W` / `SCENE_H` | `192.0` / `288.0` | `window.w` / `window.h` | 宠物整窗（上方 96 为气泡，下方 192 为猫） |
| `FOOT_Y` | `246.0`（`96 + 150`） | `foot_off_y = (246.0 * s).round() as i32` | 猫脚底相对 `window.y` 的纵向偏移 |
| `BOTTOM_PAD` | `42.0`（`288 - 246`） | `window.h - foot_off_y` | 窗口底部透明留白 |
| `HALF_WIN_W` | `96.0` | `half_win_w = window.w / 2` | 猫水平中心相对 `window.x` 的偏移 |
| `FOOT_HALF_W` | `28.0` | `(28.0 * s).round() as i32` | 脚掌半宽（防止半只脚悬空站窗角） |
| `MIN_WALK_SPAN` | `40.0` | `(40.0 * s).round() as i32` | 平台成为合法落点的最小可用 `foot_x` 跨度 |
| `MIN_STEP_HEIGHT` | `24.0` | `(24.0 * s).round() as i32` | 窗顶与 `WorkFloor` 的最小区分高度 |
| `APEX_CLEARANCE` | `16.0` | `(16.0 * s).round() as i32` | 跳跃目标窗顶上方预留的最小拱高净空 |

窗口左上角 `win = (win.x, win.y)` 与脚底点 `foot = (foot_x, foot_y)` 互转：

- `win_to_foot(win) = (win.x + half_win_w, win.y + foot_off_y)`
- `foot_to_win(foot) = (foot.x - half_win_w, foot.y - foot_off_y)`

### 2.2 与 `floor_y`、`clamp_point` 的严格对齐

既有 `behavior/geom.rs` 约定：

- `floor_y(area, window) = area.bottom().saturating_sub(window.h).max(area.y)`
- `clamp_point` 把 `win.x` 夹在 `[area.x, area.right() - window.w]`，把 `win.y` 夹在 `[area.y, floor_y]`。

为确保任何被选中的平台或跳跃顶点都**绝不被 `clamp_point` 反向顶起导致悬空或裁顶**，规定：

1. **`WorkFloor` 虚拟脚底线**：`work_floor_foot_y = floor_y + foot_off_y`（注意它比 `area.bottom()` 略高约 `BOTTOM_PAD * s`，与现有地面站立视觉严格一致）。
2. **底部剔除带**：任何 `WindowTop` 若满足 `surface_y > work_floor_foot_y - round(MIN_STEP_HEIGHT * s)`，直接过滤丢弃（否则落上去会把 `win.y` 推过 `floor_y` 撞进任务栏，或被 `clamp_point` 拉回造成脚踩空气）。
3. **顶部净空约束**：
   - 允许**站立 / 拖放承接**的 `WindowTop`：`surface_y >= area.y + foot_off_y`（保证 `win.y >= area.y`）。
   - 允许作为**自主跳跃目标**的 `WindowTop`：`surface_y >= area.y + foot_off_y + round(APEX_CLEARANCE * s)`（`246 + 16 = 262` 逻辑 px，保证 `apex_y < min(p0.y, p1.y)` 且 `win.y` 全程 `>= area.y`；接近屏幕顶部的最大化/全高窗口不会出现“猫头/气泡顶穿屏幕上沿”）。
4. **水平安全 `foot_x` 区间**：对原始可见窗顶线段 `[seg_l, seg_r]`，先做脚掌内缩再与 `clamp_point` 水平安全带求交：
   - `safe_l = (seg_l + round(FOOT_HALF_W * s)).max(area.x + half_win_w)`
   - `safe_r = (seg_r - round(FOOT_HALF_W * s)).min(area.right().saturating_sub(half_win_w))`
   - 仅当 `safe_r - safe_l >= round(MIN_WALK_SPAN * s)` 时保留该平台段。
5. **`home_nest` 纵坐标与临时窗窝约束**：
   - 现有 `behavior/geom.rs::home_nest` 把 `y` 设为 `area.bottom() - window.h - 24`（比 `floor_y` 高 24 像素）。R9c 将 `home_nest` 改为**仅保留水平边距**，`y = floor_y(area, window)`，避免猫在 `WorkFloor` 上回窝时斜向上漂浮 24 像素。
   - 现有 `behavior.rs:544` 在进入 `Sleep` 时执行 `self.nest = Point::new(ctx.window.x, ctx.window.y)`（“睡在哪哪就是窝”）。R9c 约束：**仅当 `support` 为 `WorkFloor` 时更新 `self.nest`**；在 `WindowTop` 上小睡时保留原 `WorkFloor` 窝坐标，防止窗口关闭后猫回窝走向半空。

## 3. 平台与地形管线

### 3.1 核心数据结构（位于 `whisker-core::terrain`）

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceId {
    /// 对应 `Event::Layout.areas` 的下标（空表时为 0）。
    WorkFloor(usize),
    /// `id` 为平台窗口句柄整数；`pid` 用于防 Windows HWND 回收复用误认。
    WindowTop { id: u64, pid: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub id: SurfaceId,
    /// 同一窗口被遮挡拆成多段时的稳定子序号（从左到右 0..MAX_SEGMENTS_PER_WINDOW）。
    pub seg: u8,
    /// 脚底落点纵坐标（物理像素）。
    pub y: i32,
    /// 经过脚掌内缩与 `clamp_point` 交集后的合法 `foot_x` 闭区间。
    pub safe_l: i32,
    pub safe_r: i32,
    /// 原始可见窗口顶边（用于 UI 调试与随窗相对偏移参考）。
    pub raw_l: i32,
    pub raw_r: i32,
    /// 该 `SurfaceId` 最近一次未发生超阈抖动的起始时刻（`MonoMs`）。
    pub stable_since: MonoMs,
}
```

### 3.2 平台层采集与窗口过滤（`whisker-platform-win::desktop`）

1. **显式 Z 序遍历**：现有 `desktop.rs` 使用 `EnumWindows`，注释已标明“顺序事实上从上到下但文档未承诺”。R9c 改为 `GetTopWindow(None)` 搭配 `GetWindow(hwnd, GW_HWNDNEXT)` 自顶向下遍历，单次设置**硬上限 `2048` 步**（防并发重排形成异常环或超长遍历）。
2. **精确可见外框**：Windows 10/11 的 `GetWindowRect` 包含约 7–8 像素透明缩放阴影边框，直接拿 `rect.top` 会让猫悬在标题栏上方。改为优先调用 `DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, ...)`，仅在失败时回退 `GetWindowRect`；`minimized`、`width <= 0` 或 `height <= 0` 的窗口不参与平台生成。
3. **过滤清单**（保持与现有 `desktop.rs` 一致并补齐缺口）：
   - 排除 `!IsWindowVisible(hwnd)`、`hwnd == GetShellWindow()`、`is_cloaked(hwnd)`（`DWMWA_CLOAKED`）、`IsIconic(hwnd)`（`minimized` 仍可随快照上报但不成平台）。
   - 排除 `window::is_pet_window(hwnd)`（仅匹配本进程 `PET_HWND`）以及 `WS_EX_TOOLWINDOW != 0`（**关键**：`window.rs:309` 创建宠物窗带 `WS_EX_TOOLWINDOW`，因此其他 VooCat 实例的宠物窗也靠此条被排除，不会出现“猫踩在另一只猫窗口上”）。
   - 排除空标题、`pid == 0`、`fullscreen` 窗口，以及 `IGNORED_PROCESSES`（`ctfmon.exe`、`textinputhost.exe` 等瞬态输入法窗）。
   - 若未来需要排除 VooCat 自身辅助窗（设置面板/调试窗/开箱输入窗），在 `desktop.rs` 中补充排除本进程（`pid == std::process::id()`）窗口，确保不踩自己。
4. **传递 `pid`**：`RawWindow` 已有 `pid: u32`，`whisker_core::perceive::WindowInfo` 目前缺少该字段；R9c 在 `WindowInfo` 增加 `pub pid: u32`，在 `voocat/src/runtime/sensors.rs::snapshot()` 中直接透传。

### 3.3 自顶向下水平区间减法遮挡

在 `TerrainMap::rebuild(area_idx, area, window, scale, windows, now)` 中，严格按 Z 序从顶到底处理最多 `MAX_WINDOWS = 64` 个与 `area` 相交、非最小化、非全屏的窗口：

1. 先按当前已处理的高层遮挡窗列表 `occluders` 对当前窗口 `w` 的顶边水平线段 `[w.rect.x, w.rect.right()]` 做区间减法：
   - 仅当高层窗口 `occ` 满足 `occ.y <= w.rect.y && occ.bottom() > w.rect.y`（即纵向上覆盖 `w` 的顶边；允许留 `2 * s` 容差避免紧贴误差）且 `occ` 非全屏非最小化时，从 `w` 的待保留线段集合中减去 `[occ.x, occ.right()]`。
   - 为避免猫站在几乎被挡住的窄缝里，进一步要求 `w` 顶边上方 `HEADROOM_CHECK = 48.0 * s`（至少露出猫身下半部）未被完全遮挡的逻辑可选：简单等价做法是把 `occ` 的遮挡判据放宽为 `occ.y < w.rect.y && occ.bottom() > w.rect.y - round(48.0 * s)`——**若仅判断覆盖 `w.rect.y` 容易忽略仅盖住标题栏上方 10px 以上的窗**，但同时需注意不要误杀“下沿刚好贴在 `w.rect.y` 之上的平铺窗”。因此第一版保持严格覆盖 `occ.y <= w.rect.y && occ.bottom() > w.rect.y`，在猫始终 `WS_EX_TOPMOST` 的前提下视觉最直觉且零误杀。
2. 对每条剩余可见线段执行 §2.2 的底部剔除、顶部净空与水平安全 `foot_x` 交集，单窗最多保留 `MAX_SEGMENTS_PER_WINDOW = 8` 段（按宽度降序截断）。
3. 把 `w.rect` 追加进 `occluders`（即使 `w` 自身因顶边太高未产平台，它仍遮挡下方窗口！）。
4. 全部窗口处理完后，始终追加 `WorkFloor(area_idx)`（`y = work_floor_foot_y`、`safe_l = area.x + half_win_w`、`safe_r = area.right() - half_win_w`），总平台数封顶 `MAX_PLATFORMS = 64`（`WorkFloor` 永远保留）。

### 3.4 稳定门控（防拖拽中途/弹窗跳上去）

- `TerrainMap` 维护一张定长/有界历史表（上限 `64` 条，仅保留本次快照仍存在的 `SurfaceId`）：若 `SurfaceId` 的 `rect`（`x, y, w, h`）相对上次变化均 `<= round(6.0 * s)`，沿用旧 `stable_since`；否则重置为 `now: MonoMs`。
- **`SURFACE_STABLE_MS = 1200` 仅作用于自主跳跃目标选择**。用户拖猫松手（`Drop`）与踩空兜底允许立刻落在任意当前可见平台上，无需等待 1.2 秒，保证“松手就稳稳站住”。

## 4. 双速跟踪与随窗同行

| 通道 | 频率 / 触发条件 | 用途 | 成本 |
|---|---|---|---|
| 慢通道（已有） | `SNAPSHOT_EVERY_MS = 3000ms` 或 `focus_dirty` | 全量 Z 序窗口快照、重建 `TerrainMap`、发现新平台与检测**上层遮挡变化** | 低（枚举一次约 1–2ms） |
| 快通道（新增） | 每 `100ms`（仅当 `World::tracked_window()` 为 `Some`） | 单窗查询 `Platform::window_rect(id)`，支撑猫随窗移动、及时感知缩放/最小化/关闭 | 极低（单句柄几次 Win32 调用，空闲时 0 调用） |

- **为何不用全局 `EVENT_OBJECT_LOCATIONCHANGE` 钩子**：该钩子在系统任意控件/滚动条/光标动画时高频触发，容易在主线程造成消息风暴与低级输入钩子 300ms 超时风险（见 `ARCHITECTURE.md` §10）；按需 `100ms` 单窗轮询完全可控、零新增钩子。
- **快通道结构**：
  ```rust
  pub struct TrackedWindow {
      pub id: u64,
      pub pid: u32,
      pub rect: Rect, // DWMWA_EXTENDED_FRAME_BOUNDS 回退 GetWindowRect
      pub visible: bool,
      pub minimized: bool,
      pub cloaked: bool,
  }
  // Event::WindowTracked { id: u64, state: Option<TrackedWindow>, now: MonoMs }
  ```
- **随窗同行与护栏**（当猫当前 `support == SurfaceId::WindowTop { id, pid }` 且 `LocomotionMode` 为 `Stationary | Grounded`）：
  1. **失踪/复用检测**：若 `state` 为 `None`，或 `state.pid != pid`（HWND 复用），或 `!visible || minimized || cloaked` → 立即判定本拍支撑丢失（进入宽限期）。
  2. **突变瞬移护栏**：计算窗口位移 `dx = new_rect.x - prev_rect.x`、`dy = new_rect.y - prev_rect.y`。若 `|dx| > round(400.0 * s) || |dy| > round(400.0 * s)`（如 Aero Snap、Win+Shift+Arrow 跨屏、最大化瞬间跳变）→ **不把猫瞬移拖走**，判定支撑丢失。
  3. **常规平移与缩窄**：
     - 若 `|dx|` 与 `|dy|` 均在护栏内，先按新 `rect.y` 检查底部剔除带与顶部净空；若失效则判定支撑丢失。
     - 同步更新猫的 `foot`：`foot_x += dx`、`foot_y = new_rect.y`；并把 `foot_x` 夹回该窗新的水平安全区间 `[new_safe_l, new_safe_r]`（若窗体缩窄导致 `new_safe_r - new_safe_l < MIN_WALK_SPAN * s`，判定支撑丢失）。
     - 若猫正在 `Walk`，目标点的 `x` 同步 `+ dx` 并夹回安全区间（`y` 同步更新为 `new_win_y`），避免走一半目标留在原地。
     - 随窗平移后直接更新 `self.pos` 并发出 `Effect::MoveWindow`；`world_accel` 照常提供轻微 `0.25` 跟随惯性，**不切换为 `Held`**。
  4. **遮挡检测**：快通道不读 Z 序；若用户把另一个窗口拉到猫所在窗顶上方，最多在下一个 `focus_dirty`（切焦点即刻触发）或 3000ms 慢通道快照时发现该段消失 → 进入宽限期。
  5. **宽限期（Coyote Time）**：记录 `support_lost_since: Option<MonoMs>`；连续丢失达 `COYOTE_LOST_MS = 120ms` 后发出内部 `SupportLost`，在 `ACTION_SYSTEM.md` §5.2 步骤 1 中清空 `ActionPlan`、解除 `support` 并切入 `Drop`（带 `vy = 0`）。若宽限期内支撑恢复（如单帧抖动），清零计数。

## 5. 跳跃规划与精确物理

### 5.1 跳跃类型与可达包络（1-hop，逻辑像素）

记起点脚底 `p0`，目标点脚底 `p1`，`dx = |p1.x - p0.x| / s`，`up = (p0.y - p1.y) / s`（向上为正）：

| 类型 | 纵向范围 | 水平上限 | 说明 |
|---|---|---|---|
| `JumpUp` | `up ∈ (24, 280]` | `dx ≤ 260` | 跳上更高窗顶 |
| `HopAcross` | `|up| ≤ 24` | `dx ∈ [32, 320]` | 跨过间隙跳到相邻窗顶（不同 `SurfaceId` 或非连续段） |
| `JumpDown` | `up ∈ [-520, -24)` | `dx ≤ 320` | 从窗顶跳下到更低窗顶或 `WorkFloor` |

- 起跳点 `takeoff_x`：取 `p1.x` 夹到当前支撑段 `[cur.safe_l, cur.safe_r]` 的最近点。若 `|takeoff_x - cur_foot_x| <= round(6.0 * s)` 直接进入 `Jump`；否则提交 2 步 `ActionPlan`：`[Walk { target: foot_to_win((takeoff_x, cur.y)), purpose: JumpApproach }, Jump(JumpPlan)]`。
- 着陆点 `land_x`：在目标段 `[dst.safe_l, dst.safe_r]` 内取离 `takeoff_x` 最近点，并叠加有界随机偏移（`±40 * s`，再夹回 `[dst.safe_l, dst.safe_r]`），避免每次都落在窗角同一点。

### 5.2 精确保顶点钳制时长抛物线

直接固定重力 `g0` 并简单钳制 `T` 会破坏顶点或落点；采用**重标定重力**公式（全部在 `f64` 中计算后再转 `f32`/`i32`，避免 `f32` 精度抖动）：

```text
apex_margin = clamp(24.0 + 0.12 * |p1.x - p0.x| / s, 24.0, 56.0) * s
min_apex_y  = area.y + foot_off_y                // 对应 win.y == area.y
apex_y      = max(min(p0.y, p1.y) - apex_margin, min_apex_y)

// 若 apex_y >= min(p0.y, p1.y)，说明顶部无净空，直接淘汰该候选（§2.2 已保证 ≥ 16*s）
h1 = p0.y - apex_y   // > 0
h2 = p1.y - apex_y   // > 0
g0 = 1800.0 * s

T_raw = sqrt(2 * h1 / g0) + sqrt(2 * h2 / g0)
T     = clamp(T_raw, 0.22, 0.85)                 // 秒：过短像瞬移，过长像飘浮
r     = T_raw / T
g     = g0 * r * r
t1    = T * sqrt(h1) / (sqrt(h1) + sqrt(h2))
vy0   = -g * t1                                  // 物理像素/秒（向上为负）
vx    = (p1.x - p0.x) / T                        // 物理像素/秒
```

数学验证（令 `x(t) = p0.x + vx * t`、`y(t) = p0.y + vy0 * t + 0.5 * g * t^2`）：

- `y(0) = p0.y`；
- 顶点时刻 `t1`：`vy(t1) = vy0 + g * t1 = 0`，且 `y(t1) = p0.y - 0.5 * g * t1^2 = p0.y - 0.5 * g0 * (sqrt(2*h1/g0))^2 = p0.y - h1 = apex_y >= min_apex_y`；
- 落点时刻 `T`：令 `t2 = T - t1`，同理 `0.5 * g * t2^2 = h2`，故 `y(T) = apex_y + h2 = p1.y`、`x(T) = p1.x`；
- 因 `h1 > 0, h2 > 0, g0 > 0, T >= 0.22`，全程**绝无 `NaN`、除零或顶边裁剪**。

### 5.3 三阶段生命周期（`JumpPhase`）

1. **`Anticipation`（蓄力，160–220ms）**：猫停在 `takeoff_x`、朝向 `p1.x`、下蹲压扁（`body_squash < 1`）、耳略后收。蓄力期间每拍与即将离地前复检目标平台是否仍存在且 `land_x` 仍在安全区间内（且相对原计划 `y` 偏差 `<= 24 * s`）；若目标消失/失效，直接返回 `Idle`（不消费跳跃冷却，避免卡在空等）。
2. **`Flight`（飞行，`elapsed` 从 `0` 到 `T`）**：
   - `tracked_window()` 指向目标 `WindowTop`（若目标是窗口），便于快通道 100ms 监测目标是否突然关闭或大幅移走。
   - 若目标 `WindowTop` 在飞行中途消失/最小化/被遮挡，或最新顶边相对 `p1` 位移超过 `120 * s`，**立即中断 `Jump` 并切入 `Drop`**，继承当前瞬时速度 `(vx, vy0 + g * t)`（自然坠落到下方最近平台，不凭空踩在消失窗口上）。
   - 若 `elapsed >= T`，对齐 `foot = p1`（若目标窗口小幅微移 `<= 24 * s`，贴合最新 `y` 与安全 `x`），切入 `Landing`。
3. **`Landing`（落地缓冲，180–240ms）**：绑定 `support = target.id`，触发 `rig_blender.apply_impulse` 与 `landing_fx`，记录 `recent_surfaces` 与跳跃冷却 `JUMP_COOLDOWN_MS = 18_000`，结束后返回 `Idle`（或继续 `ActionPlan` 后续步骤）。

### 5.4 防往返、门控与窗顶入睡路径

- **门控与权重**：`WanderFrequency == Off`、`settings.window_terrain == false`、`AmbientPolicy::Quiet`、`fatigue > 75` 或 `cover.is_active()` 时，自主 `Jump` 权重为 `0.0`。`Jump` 进入 `select_next()` 的自主候选池，按 `ACTION_SYSTEM.md` §5.4 接受 `lively`/`chill`/`fatigue`/`weight` 调制。
- **防乒乓往返**：`recent_surfaces` 为定长 4 槽循环记录（`(SurfaceId, MonoMs)`），60 秒内曾落过的平台得分乘 `0.2`；叠加 `JUMP_COOLDOWN_MS = 18_000`。
- **窗顶犯困回窝路径**：当 `wants_sleep` 触发且当前 `support` 为 `WindowTop` 时：
  1. 优先尝试规划 1-hop `JumpDown` 到 `WorkFloor`（目标尽量靠近 `self.nest.x`），生成 `Plan[Walk(takeoff), Jump(WorkFloor), Walk(Nest), Sleep]`（`MAX_PLAN_STEPS = 4` 刚好容纳；若已在起跳点则省略第一步）。
  2. 若当前窗顶高于 `520 * s`（单跳够不到 `WorkFloor`）或无合法起跳，则在当前 `WindowTop` 原地 `Plan[Yawn?, Sleep]`，**不覆写 `self.nest`**，且继续保持 `tracked_window`；若睡梦中窗口关闭/最小化/移走，`SupportLost` 唤醒并转入 `Drop`。

## 6. 拖拽松手 `Drop` 吸附规则

承接 R9b（`DROP_OFFSET_Y = 44.0` 已废弃），`Drop` 每拍推进物理速度与位置（物理像素）：

- 常量：`FALL_G = 1800.0 * s`，`MAX_FALL_VY = 1400.0 * s`；初始 `vy = (win_vel[1] * s).clamp(0.0, 650.0 * s)`（拖拽松手 `vx = 0`；飞行中断转 `Drop` 保留 `vx` 并按空气阻力/水平阻尼衰减或直接夹在 `[area.x + half_win_w, area.right() - half_win_w]`）。
- **起落瞬时吸附**：进入 `Drop` 且 `vy >= 0` 时，若存在平台 `p` 满足 `foot_x ∈ [p.safe_l, p.safe_r]` 且 `foot_y ∈ [p.y - round(4.0 * s), p.y + round(2.0 * s)]`，直接吸附到 `p` 进入落地缓冲（`landing_ms = Some(0)`）。
- **连续扫描防隧穿**：每拍先算 `prev_foot_y` 与 `next_foot_y`（`dt <= 0.25s`）。仅当 `vy >= 0`（向下）时，在 `TerrainMap` 中查找所有满足：
  - `next_foot_x ∈ [p.safe_l, p.safe_r]`
  - `prev_foot_y <= p.y && next_foot_y >= p.y`
  的平台，取 **`p.y` 最小**（最先撞到的最高平台）作为落点；因 `WorkFloor` 永远存在且位于最底，必有落点（若因 `next_foot_y > work_floor_foot_y` 越界则兜底落到 `WorkFloor`）。
- **高落差与台词**：若落差 `(land_y - start_y) > round(180.0 * s)` 或 `from_struggle == true`，提高落地压扁冲量并通过 `SpeechGate` 按概率发出 `FlavorReason::Dropped`。
- **禁用窗顶地形时**：`TerrainMap` 仅含 `WorkFloor`，退化为 R9b 的精确落底行为。

## 7. 多屏、DPI、全屏与配置

- **单屏作用域**：`TerrainMap` 仅构建猫当前所在 `area`（与 `World::area()` 一致）的平台；`Jump` 与 `Walk` 绝不跨 `area` 边界。
- **跨屏与 DPI 切换**：拖拽跨屏或 `WM_SETTINGCHANGE` / `Unlock` / `RemoteConnect` 触发 `Event::Layout` 时，立即清零旧 `support` 与 `recent_surfaces` 并重建 `TerrainMap`；若此时非 `Held` 且脚下无支撑（例如显示器分辨率缩小或拔掉副屏），直接转入 `Drop` 落回新 `area` 的 `WorkFloor` 或下方平台。
- **全屏低打扰**：`Perception::has_fullscreen()` 为真时（`AmbientPolicy::Quiet`）禁止自主 `Jump`，但不阻断已在进行的 `Jump`/`Drop` 落地，也不阻断因支撑消失触发的 `Drop`。
- **配置开关（`settings.toml`）**：新增 `window_terrain: bool`（默认 `true`，`#[serde(default = "default_true")]` 保持旧配置兼容）。同步暴露给 `voocat settings show|set --window-terrain on|off`、热重载 `reload-settings` 与 `World::set_window_terrain(bool)`；关闭时若猫正站在 `WindowTop` 上，立即触发 `SupportLost -> Drop` 回到 `WorkFloor`，并停止 100ms 快通道轮询。

## 8. 跨 crate 最小接口增量

| crate | 文件 | 最小改动 |
|---|---|---|
| `whisker-core` | `terrain.rs`（新） | `SurfaceId`、`Platform`、`TerrainMap`（遮挡区间减法、稳定门控、扫描查询、可达候选） |
| `whisker-core` | `perceive.rs` | `WindowInfo` 增加 `pub pid: u32` |
| `whisker-core` | `event.rs` | 新增 `Event::WindowTracked { id: u64, state: Option<TrackedWindow>, now: MonoMs }` |
| `whisker-core` | `behavior/` | 新增 `Behavior::Jump`、`ActionPayload::Jump`、`WalkPurpose::JumpApproach`；`home_nest` 纵坐标对齐 `floor_y`；`Sleep` 仅在 `WorkFloor` 更新 `nest` |
| `whisker-core` | `world.rs` | 持有 `TerrainMap`、`support: Option<SurfaceId>`、`support_lost_since`、`window_terrain: bool`；暴露 `tracked_window() -> Option<u64>`、`set_window_terrain`、`support_info()` |
| `whisker-platform` | `info.rs`、`platform.rs` | 新增 `TrackedWindow`；`Platform` trait 新增 `fn window_rect(&self, id: u64) -> io::Result<Option<TrackedWindow>>`（默认返回 `Ok(None)`，headless 可注入假表） |
| `whisker-platform-win` | `desktop.rs`、`platform.rs` | 显式 `GetTopWindow`/`GW_HWNDNEXT`（上限 2048）；`DWMWA_EXTENDED_FRAME_BOUNDS` 回退 `GetWindowRect`；排除本进程窗口；实现 `window_rect` |
| `voocat` | `settings.rs`、`runtime/sensors.rs`、`runtime/control.rs`、`commands/` | 新增 `window_terrain` 配置；透传 `pid`；按 `tracked_window()` 每 100ms 驱动快通道；新增 `sim-windows`（注入虚拟窗口列表）、`sim-jump`（测试触发跳跃）与 `status --json` 的 `support` / `platforms` 字段 |

> **与 `audit/robustness` 的关系**：`audit/robustness` 正在改动 `desktop.rs`、`window.rs` 与 `whisker-core`；R9c 必须在 `audit/robustness` 与 R9b 合入 `main` 后再切出实现。

## 9. US-9 预留（躲窗后探头，R9d）

`docs/PRODUCT.md` 中的 US-9（“猫躲到窗口后面只探个头”）故意**不放进 R9c**，因为其核心难点是层叠遮挡而非平台站立。两条候选方案对比如下：

| 方案 | 做法 | 优点 | 缺点 / 风险 |
|---|---|---|---|
| **A. 保持 `TOPMOST` + `Canvas` 局部裁剪（推荐）** | 窗口仍置顶，在 `whisker-render` 中用目标窗口的 `DWMWA_EXTENDED_FRAME_BOUNDS` 反向裁剪猫身，只露出边缘外探出的头与前爪 | 绝不破坏 `WS_EX_TOPMOST`、不抢焦点、不与系统 Z 序打架、headless 可 100% 复现出图 | 需把裁剪矩形同步给 `on_body` 命中测试；多窗重叠边界需要精确同步（快通道 100ms 可复用） |
| **B. `SetWindowPos` 动态降 Z 序** | 临时把猫窗口插到目标窗口 `HWND` 之后 | OS 合成器原生裁剪，无延迟 | 易被其他全屏/置顶窗永久压死、失焦恢复复杂、RDP/UIA 兼容性差、难以 headless 验证 |

R9c 在 `TerrainMap` 中保留了 `raw_l`/`raw_r` 与目标 `SurfaceId { id, pid }`，R9d 直接复用快通道与 `WindowTop` 的侧边/顶边坐标，无需重做地形层。

## 10. 风险、未实测清单与验证矩阵

### 已知风险与需真机验证项（未实测）

- **未实测**：Windows 10/11 各类自绘客户端窗口（Electron/Chrome/WPF/UWP）下 `DWMWA_EXTENDED_FRAME_BOUNDS` 与肉眼可见标题栏上沿的 1–2px 偏差及高 DPI（125%/150%/200%）缩放一致性。
- **未实测**：高负载交互会话中用户连续拖动第三方窗口时，100ms 快通道轮询是否会有明显“猫晚半拍跟上”的视觉滞后（若实测偏慢，仅需把轮询周期调至 50ms，无需改架构）。
- **未实测**：`GetTopWindow` + `GW_HWNDNEXT` 在含虚拟桌面、Windows Terminal、全屏无边框游戏及置顶悬浮窗（如画中画）场景下的真实 Z 序与遮挡表现。
- **未实测**：无标题但用户肉眼可见的特殊应用窗（如部分游戏/播放器）会被现有 `!title.is_empty()` 过滤掉，保持与 R2 隐私/噪声策略一致。

### 验证不变量矩阵

| 编号 | 不变量 / 验证项 | 验证方式 |
|---|---|---|
| INV-T1 | **无悬空/无裁顶**：任意生成平台的 `foot_to_win((safe_l..=safe_r, y))` 全部落在 `clamp_point` 合法区域内；所有跳跃顶点 `apex_y >= area.y + foot_off_y` | `terrain` 属性/边界单元测试 |
| INV-T2 | **抛物线精确性**：覆盖短跳（命中 `T = 0.22s`）、中跳、长跳（命中 `T = 0.85s`）、上跳、跨跳、下跳与 0.5x–3.0x DPI，验证 `|y(t1) - apex_y| < 1e-3`、`|y(T) - p1.y| < 1e-3`、零 `NaN` | `whisker-core` 单元测试 |
| INV-T3 | **遮挡减法正确性**：高层窗覆盖低层窗左半/右半/中段（拆为 2 段）/全段；高于顶空但仍覆盖下方窗的窗口仍参与遮挡；总段数不超上限 | `terrain` 单元测试 |
| INV-T4 | **单向防隧穿**：极高速 `Drop`（`MAX_FALL_VY` 且 `dt = 250ms`）从上方穿过窗顶时必被最先经过的最高平台拦截，不穿透到底 | `world` 单元测试 |
| INV-T5 | **HWND 复用与瞬移护栏**：同 `id` 不同 `pid` 立刻触发失撑；单次位移 `> 400 * s` 触发失撑而不瞬移拖走猫；宽限期 `< 120ms` 恢复不掉落，`>= 120ms` 转 `Drop` | `world` 单元测试 |
| INV-T6 | **随窗同行与缩窄**：常规平移 `<= 400 * s` 时猫保持相对偏移且不进 `Held`；窗体缩窄仍宽于 `MIN_WALK_SPAN` 时猫贴紧安全边；缩窄过小触发 `Drop` | `world` 单元测试 |
| INV-T7 | **空中/蓄力目标消失**：`Anticipation` 阶段目标消失无害回 `Idle`；`Flight` 阶段目标消失或移走 `> 120 * s` 切 `Drop` 继承瞬时速度 | `world` 单元测试 |
| INV-T8 | **窗顶入睡不污染窝**：在 `WindowTop` 上 `Sleep` 后 `nest` 仍指向 `WorkFloor`；`home_nest.y == floor_y`；窗口消失后睡猫惊醒 `Drop` | `behavior` / `world` 单元测试 |
| INV-T9 | **稳定门控区分**：新出现 `< 1200ms` 的窗口不被选为自主跳跃目标，但拖拽松手 `Drop` 可立刻落上去 | `terrain` / `world` 单元测试 |
| INV-T10 | **资源有界与开关关闭**：`MAX_WINDOWS = 64`、`MAX_PLATFORMS = 64`、`GetWindow` 遍历上限 `2048`；`window_terrain = false` 时 `tracked_window()` 为 `None` 且窗上猫安全落底；`WanderFrequency::Off` 与全屏 `Quiet` 不自主跳窗 | 单元测试 + `voocat bench` |

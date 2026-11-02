# 跳跃与窗口地形互动设计

> 本文定义 VooCat 的桌面窗口地形识别、平台跳跃与随窗同行方案，对应 `docs/ROADMAP.md` 中 **R9c**（US-19，**已实现**），并涵盖 **R9d**（US-9 躲窗后探头与窗后穿行，**进行中**，见 §9 与 §7）。所有状态机、仲裁与骨骼混合均建立在 `docs/ACTION_SYSTEM.md` 之上，不另起一套平行引擎。

**阅读导航**：§1 定位与非目标 · §2 精确坐标契约 · §3 平台与地形管线 · §4 双速跟踪与随窗同行 · §5 跳跃规划与精确物理 · §6 拖放吸附规则 · §7 多屏、DPI 与配置 · §8 跨 crate 接口增量 · §9 US-9（R9d） · §10 风险、未实测与验证矩阵

## 1. 定位、原则与非目标

1. **复用 `ACTION_SYSTEM.md` 底座**：仅新增 `Behavior::Jump`（`Priority::Physical`、`LocomotionMode::Airborne`）与 `ActionPayload::Jump(JumpState)`，复用 `ActionPlan`（`Walk(JumpApproach) -> Jump`）、`SupportReq`、`SupportLost -> Drop`、`WanderFrequency` 与 `AmbientPolicy::Quiet`。
2. **第一版采用单向平台（One-Way Platform）**：只把可见顶层窗口的**上边缘**建模为可站立/可着陆的水平支撑段。向上跳跃可从窗口下方穿过，仅向下运动（`Drop` 或 `Jump` 落点）才与平台发生承接。
3. **保持 `192×288` 整窗与 `WS_EX_TOPMOST`**：不改宠物窗口尺寸与 Z 序，不引入额外 Win32 钩子，不改变点击穿透与 `WS_EX_NOACTIVATE` 契约。
4. **明确非目标（不做）**：
   - 不做完整 2D 刚体物理引擎（但在地面 `WorkFloor` 上提供基于紧凑身体包围盒的防水平穿窗阻挡与绕行跳上，见 §7）。
   - 不做跨显示器跳跃（跨屏仅通过拖拽 `DragDelta`）。
   - 不做无界全局寻路；仅在单屏 `MAX_PLATFORMS = 64` 平台图上做默认最多 **`MAX_JUMP_HOPS = 4`** 跳（调试面板可调至 6 跳）的固定容量 Dijkstra 连续跳跃规划（见 §5.1）。
   - 不降低宠物窗口 Z 序；US-9 躲窗后探头与窗后穿行按 R9d 方案 A（`TOPMOST` + `Canvas` 局部裁剪）实现（见 §9 与 §7）。
   - 不在 R9c 做“蹲在窗口侧边爬梯子”或“扒在窗口下沿荡秋千”。

## 2. 精确坐标契约

所有平台与轨迹计算都在**物理像素**（虚拟桌面坐标系，与 `Event::Layout`、`Event::Windows`、`Effect::MoveWindow` 一致）中进行，逻辑常量统一乘以归一化缩放因子：

复用 `crate::geom::safe_scale`（位于 `crates/whisker-core/src/geom.rs`，由 `terrain.rs` 与 `behavior` 内部直接调用）：

```rust
pub fn safe_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale.clamp(0.25, 16.0) } else { 1.0 }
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

既有 `geom.rs` / `behavior/geom.rs` 约定（`floor_y` 位于 `crates/whisker-core/src/geom.rs`，`behavior/geom.rs` 保留 `home_nest` 等）：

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
   - `max_foot_x = area.right().saturating_sub(window.w).max(area.x).saturating_add(half_win_w)`（兼容奇数 `window.w` 与极窄工作区，严格满足 `clamp_point` 上界）
   - `safe_r = (seg_r - round(FOOT_HALF_W * s)).min(max_foot_x)`
   - 仅当 `safe_r - safe_l >= round(MIN_WALK_SPAN * s)` 时保留该平台段。
5. **`home_nest` 纵坐标与临时窗窝约束**：
   - `behavior/geom.rs::home_nest` **仅保留水平边距**，`y = floor_y(area, window)`（旧版 R9b 曾高出 `floor_y` 24 像素，现由 `World::restore` 与 `start_sleep_plan` 自动对齐），避免猫在 `WorkFloor` 上回窝时斜向上漂浮。
   - `behavior/enter.rs::enter_step` 进入 `Sleep` 时**仅当 `support` 为 `WorkFloor` 时更新 `self.nest`**；在 `WindowTop` 上小睡时保留原 `WorkFloor` 窝坐标，防止窗口关闭后猫回窝走向半空。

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

1. **显式 Z 序遍历**：`desktop.rs` 使用 `GetTopWindow(None)` 搭配 `GetWindow(hwnd, GW_HWNDNEXT)` 自顶向下遍历（替代不承诺顺序的 `EnumWindows`），单次设置**硬上限 `2048` 步**与 `visited` 集合防环，遇到并发销毁/重排最多重试 `MAX_VISIBLE_ATTEMPTS = 3` 次，仍失败则返回 `Err` 让 `sensors.rs` 沿用旧快照（绝不交回残缺列表误判遮挡与全屏）。
2. **精确可见外框与 DPI**：`desktop::visible()` 与 `window_rect()` 入口均先调 `ensure_dpi()`（`AtomicBool` 缓存一次 `window::init_dpi()`，确保 Per-Monitor V2 感知，避免回退 `GetWindowRect` 返回虚拟化坐标）。优先调用 `DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, ...)`，失败或空矩形时回退 `GetWindowRect` 并检查返回值（仅在 `!IsWindow(hwnd)` 时跳过该窗，其余错误触发重试/上抛，复用 `rect_from_win32` 与 `window_text`）。`minimized`、`w <= 0` 或 `h <= 0` 的窗口不成平台。
3. **过滤清单**（明确区分平台层与运行时层归属）：
   - **平台层 `desktop.rs`**：排除 `!IsWindowVisible(hwnd)`、`hwnd == GetShellWindow()`、`is_cloaked(hwnd)`（`DWMWA_CLOAKED`）、空标题、`tid == 0 || pid == 0`、`window::is_pet_window(hwnd)`（匹配本进程 `PET_HWND`）、**强制排除本进程 `pid == std::process::id()`**（因 `settings_dialog.rs` 无 `WS_EX_TOOLWINDOW`），以及 `WS_EX_TOOLWINDOW != 0`（**关键**：宠物窗带 `WS_EX_TOOLWINDOW`，因此其他 VooCat 实例的宠物窗也靠此条被排除）。注：`IsIconic(hwnd)` 窗口仍随快照上报（`minimized: true`），由地形层跳过不成平台。
   - **运行时 `sensors.rs`**：在 `snapshot()` 中按 `w.exe_path` 补充过滤 `IGNORED_PROCESSES`（`ctfmon.exe`、`textinputhost.exe` 等）；`fullscreen` 继续由 `sensors.rs::is_fullscreen()` 判定。
4. **传递 `pid`**：`whisker_core::perceive::WindowInfo` 包含 `pub pid: u32`，由 `voocat/src/runtime/sensors.rs::snapshot()` 直接透传自 `RawWindow::pid`。

### 3.3 自顶向下水平区间减法遮挡

在 `TerrainMap::rebuild(area_idx, area, window, scale, windows, now)`（`Event::Windows` 未带 `MonoMs`，调用方在 `observe()`、`SimWindows` 与 `apply_world_settings()` 中先调 `World::note_mono(now)`，`now` 取 `World::last_mono`）中，严格按 Z 序从顶到底处理最多 `MAX_WINDOWS = 64` 个与 `area` 相交、非最小化、非全屏的窗口：

1. 先按已处理的高层遮挡窗列表 `occluders` 对当前窗口 `w` 的顶边 `[w.rect.x, w.rect.right()]` 做水平区间减法：当 `occ.y <= w.rect.y && occ.bottom() > w.rect.y`（严格覆盖顶边，不加额外容差，也不向上扩检以免误杀紧贴其上的平铺窗）且 `occ` 非全屏非最小化时，减去 `[occ.x, occ.right()]`。
2. 对每条剩余可见线段执行 §2.2 的底部剔除、顶部净空与水平安全 `foot_x` 交集，单窗最多保留 `MAX_SEGMENTS_PER_WINDOW = 8` 段（按宽度降序截断）。
3. 把 `w.rect` 追加进 `occluders`（即使 `w` 自身因顶边太高未产平台，它仍遮挡下方窗口！）。
4. 全部窗口处理完后，始终追加 `WorkFloor(area_idx)`（`y = work_floor_foot_y`、`safe_l = area.x + half_win_w`、`safe_r = area.right().saturating_sub(window.w).max(area.x).saturating_add(half_win_w)`），总平台数封顶 `MAX_PLATFORMS = 64`（`WorkFloor` 永远保留）。

### 3.4 稳定门控（防拖拽中途/弹窗跳上去）

- `TerrainMap` 维护一张定长/有界历史表（上限 `64` 条，仅保留本次快照仍存在的 `SurfaceId`），为每个窗口记录 `stable_anchor` 与 `stable_since`：若 `rect`（`x, y, w, h`）相对 `stable_anchor` 变化均 `<= round(6.0 * s)`，沿用旧 `stable_anchor` 与 `stable_since`；否则把 `stable_anchor` 与 `stable_since` 同步重置为 `(rect, now: MonoMs)`（防止 100ms 快通道下慢速拖拽逐拍漂移绕过稳定门控）。
- **`SURFACE_STABLE_MS = 1200` 仅作用于自主跳跃目标选择**。用户拖猫松手（`Drop`）与踩空兜底允许立刻落在任意当前可见平台上，无需等待 1.2 秒，保证“松手就稳稳站住”。

## 4. 双速跟踪与随窗同行

| 通道 | 频率 / 触发条件 | 用途 | 成本 |
|---|---|---|---|
| 慢通道（已有） | `SNAPSHOT_EVERY_MS = 3000ms`、`focus_dirty` 或 `terrain_recheck` | 全量 Z 序窗口快照、重建 `TerrainMap`、发现新平台与检测**上层遮挡变化** | 低（枚举一次约 1–2ms） |
| 快通道（新增） | 每 `100ms`（仅当 `World::tracked_window()` 为 `Some`） | 单窗查询 `Platform::window_rect(id)`，支撑猫随窗移动、及时感知缩放/最小化/关闭 | 极低（单句柄几次 Win32 调用，空闲时 0 调用） |

- **为何不用全局 `EVENT_OBJECT_LOCATIONCHANGE` 钩子**：该钩子在系统任意控件/滚动条/光标动画时高频触发，容易在主线程造成消息风暴与低级输入钩子 300ms 超时风险（见 `ARCHITECTURE.md` §10）；按需 `100ms` 单窗轮询完全可控、零新增钩子。
- **快通道结构**（定义在 `whisker-core::terrain`，由 `whisker-platform::info` 直接 `pub use`，避免跨 crate 循环依赖）：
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
     - 若 `|dx|` 与 `|dy|` 均在护栏内，先按新 `rect.y` 检查底部剔除带与顶部净空，并对新顶边复用最近一次慢通道中位于该窗之上的 `occluders` 再次裁剪（若位置或尺寸变化且存在遮挡窗，置位 `World::terrain_recheck` 由 `sensors.rs::take_terrain_recheck()` 单独触发一次慢通道复核，不污染 `focus_dirty`）；若无有效段则判定支撑丢失。
     - 同步更新猫的 `foot`：`foot_x += dx`、`foot_y = new_rect.y`；并把 `foot_x` 夹回新安全区间 `[new_safe_l, new_safe_r]`（若跨度 `< MIN_WALK_SPAN * s` 则判定支撑丢失）。
     - 若猫正在 `Walk`，目标点同步 `+ dx` 并夹回安全区间（`y` 更新为 `new_win_y`）。随窗平移直接更新 `self.pos` 并发 `Effect::MoveWindow`；`world_accel` 保持 `0.25` 轻惯性，**不切换为 `Held`**。
  4. **遮挡检测与失撑原因隔离**：快通道不读 Z 序。将宽限记录附带原因 `support_lost: Option<SupportLost>`（含 `since`/`count`/`reason`/`vanished`）（`LostReason::{MissingOrMoved, Occluded}`）：**快通道只能清除 `MissingOrMoved`，绝不能清除 `Occluded`**（`Occluded` 仅能由慢通道 `Event::Windows` 重建确认重新可见后清除），防止快通道把慢通道的遮挡计时不断清零导致猫永不掉落。
  5. **宽限期、入队顺序与错误处理**：因 `observe()` 受 `tick_due` 量化（`Full60` 112ms、`Idle30` 132ms、`Sleep12` 166ms），改为**连续丢失次数 + 时间窗**双门控：至少**连续 2 次**丢失且持续 `>= COYOTE_LOST_MS = 240ms` 后触发 `SupportLost`（清空 `ActionPlan`、解除 `support`、切入 `Drop(vy = 0)`）。`sensors.rs` 须先调 `World::note_mono(mono)`，并按 `PasswordFocus` → `WindowTracked` → `Focus` → `Windows` → `Observe` → `Tick` 入队（确保隐私门控先于 `Speak`/`Flavor`，且窗口与支撑判定同拍生效、不因 `Observe` 抢跑多拖 1 帧）。`Platform::window_rect` 返回 `Err(e)` 时记降频 warn 日志并沿用上一拍状态（既不误清也不误推进宽限，与 `sensors.rs` 快照错误处理一致）。
  6. **窗顶 `Grounded` 移动约束**：当 `support == WindowTop` 时，所有 `Grounded` 移动（`Walk(Wander)`、`ChaseCursor`、`ChasePeer`）目标 `foot_y` 锁定为当前平台 `cur.y`，目标 `foot_x` 与每拍 `walk_to` 均夹在 `[cur.safe_l, cur.safe_r]` 内（而非整块 `ctx.work` 与 `floor_y`）。贴边仍够不到目标时：`ChasePeer` 沿用 `arrived -> Idle + 冷却`，`ChaseCursor` 转为 `Watch` 或 `Idle`。同时将 `behavior.rs` 的到达阈值统一为 `round(6.0 * s).max(1)`。

## 5. 跳跃规划与精确物理

### 5.1 跳跃类型、体格包络与连续多跳（逻辑像素）

记起点脚底 `p0`，目标点脚底 `p1`，`dx = |p1.x - p0.x| / s`，`up = (p0.y - p1.y) / s`（向上为正）。基准包络 `JumpEnvelope::DEV_FIXED`（逻辑像素）：

| 类型 | 纵向范围 | 水平上限 | 说明 |
|---|---|---|---|
| `JumpUp` | `up ∈ (24, 280]` | `dx ≤ 260` | 跳上更高窗顶 |
| `HopAcross` | `|up| ≤ 24` | `dx ∈ [32, 320]` | 跨过间隙跳到相邻窗顶（不同 `SurfaceId` 或非连续段） |
| `JumpDown` | `up ∈ [-520, -24)` | `dx ≤ 320` | 从窗顶跳下到更低窗顶或 `WorkFloor` |

- **体重与肌肉量调制接口**：`terrain/query.rs` 提供 `JumpEnvelope::from_body(body_weight_kg, muscle)`（以默认 `4.5 kg` / `35.0` 肌肉量为基准，`factor = (1 + (muscle - 35) * 0.0045 - (weight - 4.5) * 0.065).clamp(0.72, 1.28)`，`down_max_y` 使用半幅系数 `[0.82, 1.15]`）。开发期由 `USE_FIXED_DEV_ENVELOPE = true` 锁死为 `DEV_FIXED`，保证调试阶段行为稳定。
- **起跳与跳下避窗**：从 `WorkFloor` 跳向 `WindowTop` 且当前在目标窗外侧时，通过 `outside_jump_candidate_with_envelope` 重映射到窗外起跳；从窗顶 `JumpDown` 时，通过 `outside_jump_down_candidate` 剔除起跳窗自身（含悬空窗）与目标高度障碍窗的 `BODY_HALF_W` 开区间并避开路径上更高窗口，走到窗口边缘再跳向窗外空地（全宽窗等无窗外落点时拒绝）。`validate_jump_launch` 与 `jitter_land_x` 同步复核 `is_jump_down_landing_clear`。
- **连续多跳路由（`terrain/path.rs`）**：`plan_jump_routes` / `plan_jump_route_to`（与 `reachable_remapped_jumps` 共用 `RouteQuery` 查询上下文）在 `MAX_PLATFORMS = 64` 平台图上运行固定容量 Dijkstra，最多规划 `MAX_JUMP_HOPS = 4` 跳，按 `(跳数, 总水平行程, 平台序号)` 择优。`ActionPlan` 容量提升至 `MAX_PLAN_STEPS = 12`，由 `begin_jump_route` 预检全部抛物线后串联 `[Walk(JumpApproach)?, Jump, ..., tail?]`（全设 `StepFail::Abort`）。`sim-jump`（返回 `hops`/`first_land_x`/`first_land_y`）、右键菜单（含 `连跳到最高窗`）、地面遇高窗避障及窗顶犯困回窝均已接入。
- 着陆点 `land_x`：在目标段 `[dst.safe_l, dst.safe_r]` 内取离 `takeoff_x` 最近点，并叠加有界随机偏移（`±40 * s`，再夹回 `[dst.safe_l, dst.safe_r]`），避免每次都落在窗角同一点。

### 5.2 精确保顶点钳制时长抛物线

直接固定重力 `g0` 并简单钳制 `T` 会破坏顶点或落点；采用**重标定重力**公式（全部在 `f64` 中计算后再转 `f32`/`i32`，避免 `f32` 精度抖动）：

```text
apex_margin = clamp(24.0 + 0.12 * |p1.x - p0.x| / s, 24.0, 56.0) * s
min_apex_y  = area.y + foot_off_y                // 对应 win.y == area.y
apex_y      = max(min(p0.y, p1.y) - apex_margin, min_apex_y)

// 起点 p0.y 可能来自 246*s 仅站立贴顶窗（§2.2 仅约束终点 p1.y ≥ 262*s）：
// - 向高处或等高跳跃（含 JumpUp 与平/上倾 HopAcross，p1.y <= p0.y）：要求 h1 > 0 && h2 > 0，否则淘汰
// - 向低处跳跃（含 JumpDown 与下倾 HopAcross，p1.y > p0.y）：允许 h1 >= 0（只要 h1 + h2 > 0；h1 == 0 时 t1 = 0, vy0 = 0 水平蹬出下坠，防困死）
h1 = p0.y - apex_y
h2 = p1.y - apex_y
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
- 因 `h1 >= 0, h2 >= 0, h1 + h2 > 0, g0 > 0, T >= 0.22`，全程**绝无 `NaN`、除零或顶边裁剪**。

### 5.3 三阶段生命周期（`JumpPhase`）

1. **`Anticipation`（蓄力，160–220ms）**：猫停在 `takeoff_x`、朝向 `p1.x`、下蹲压扁（`body_squash < 1`）、耳略后收。`current.requires_support()` 在此阶段返回 `true`，`tracked_window()` 继续盯住当前起跳窗（若起跳窗消失触发 `SupportLost`，立即转 `Drop`）；同时每拍与离地前复检目标平台是否仍在安全区间内且相对 `p1` 偏差 `<= 24 * s`（失效则退回 `Idle`，不消费跳跃冷却）。
2. **`Flight`（飞行，`elapsed` 从 `0` 到 `T`）**：
   - `tracked_window()` 切换为目标 `WindowTop`（若目标是窗口），便于快通道 100ms 监测目标关闭或大幅移走。
   - 飞行中途若目标 `WindowTop` 消失/最小化/被遮挡，或相对 `p1` 位移 `> 120 * s`，**立即中断 `Jump` 切入 `Drop`**，将 `vx` 与 `vy`（非有限值归零）均钳制到 `[-MAX_FALL_VY * s, MAX_FALL_VY * s]` 后继承。
   - 到达 `elapsed >= T` 时闭合全部分区：若目标仍有效且相对 `p1` 偏差 `<= 24 * s`，贴合最新 `y` 与安全 `x` 进入 `Landing`；若偏差落在 **`(24 * s, 120 * s]`**（或目标已失效），**不对齐过期 `p1`**，直接转入 `Drop` 继承当前钳制后速度自然落向下方平台。
3. **`Landing`（落地缓冲，180–240ms）**：绑定 `support = target.id`，触发 `rig_blender.apply_impulse` 与按 `LandingSurface` 分流的 `landing_fx`（`Ground` 保持 950ms 棕色椭圆地面 + 420ms 扬尘；`Window` 为 340ms 冷灰细接触影线 + 窗缘微高光 + 严格落在 `y <= 149.5` 的对称冷白/青灰轻触弧，`landing_dust = 0.0`），记录 `recent_surfaces` 与跳跃冷却 `JUMP_COOLDOWN_MS = 18_000`，结束后返回 `Idle`（或继续 `ActionPlan` 后续步骤）。
4. **起跳前与空中眼神锁定**：在 `Walk(JumpApproach)`（经 `ActionPlan::peek()` 读取后续 `Jump`）、`Jump(Anticipation)`、`Jump(Flight)` 以及 `Jump(Landing)` 前半段，`gaze_override` 锁定为 `GazeOverride::Point(plan.land_foot)`（优先级位于 `Sleep -> Suppress` 之后、`micros.gaze_override` 之前），确保起跳前盯住落点而非鼠标。

### 5.4 防往返、门控与窗顶入睡路径

- **门控与权重**：`WanderFrequency == Off`、`settings.window_terrain == false`、`AmbientPolicy::Quiet`、`fatigue > 75` 或 `cover.is_active()` 时，自主 `Jump` 权重为 `0.0`。`Jump` 进入 `select_next()` 的自主候选池，按 `ACTION_SYSTEM.md` §5.4 接受 `temperament`/`effective_lively`/`fatigue`/`weight` 调制。
- **防乒乓往返**：`recent_surfaces` 为定长 4 槽 LRU（`(SurfaceId, MonoMs)`，命中刷新时间戳、满槽淘汰最久未访槽位），60 秒内曾落过的平台得分乘 `0.2`；叠加 `JUMP_COOLDOWN_MS = 18_000`。
- **窗顶犯困回窝路径**：当 `wants_sleep` 触发且当前 `support` 为 `WindowTop` 时：
  1. 优先通过 `plan_jump_route_to(..., require_stable = true)` 规划 1~4 跳且避窗的路线到 `WorkFloor`（`WorkFloor` 恒放行，中间中转窗须满足稳定门控；末跳尽量靠近 `self.nest.x`），串联尾步 `Walk(Nest)` 与 `Sleep`（所有助跑与跳跃均为 `StepFail::Abort`，且中途 `wants_sleep` 撤销时立即中止）。
  2. 若经安全边缘与稳定中转窗仍够不到 `WorkFloor`，则在当前 `WindowTop` 原地 `Plan[Yawn?, Sleep]`，**不覆写 `self.nest`**，且继续保持 `tracked_window`；若睡梦中窗口关闭/最小化/移走，`SupportLost` 唤醒并转入 `Drop`。

## 6. 拖拽松手 `Drop` 吸附规则

承接 R9b（`DROP_OFFSET_Y = 44.0` 已废弃），`Drop` 每拍推进物理速度与位置（物理像素）：

- 逻辑常量：`FALL_G = 1800.0`、`MAX_FALL_VY = 1400.0`（物理计算时分别乘以缩放 `s`）；拖拽松手初始 `vx = 0`、`vy = (win_vel[1] * s).clamp(0.0, 650.0 * s)`；飞行中断转 `Drop` 将 `vx` 与 `vy`（非有限值归零）均钳制到 `[-MAX_FALL_VY * s, MAX_FALL_VY * s]`。水平速度每拍按固定阻尼 `vx *= (-2.5 * dt).exp()` 衰减；触及左右边界 `[area.x + half_win_w, max_foot_x]` 时 `vx = 0`；上升段（`vy < 0`）触及顶边 `area.y + foot_off_y` 时立即 `vy = vy.max(0.0)` 防吸顶。
- **起落瞬时吸附**：进入 `Drop` 且 `vy >= 0` 时，若存在平台 `p` 满足 `foot_x ∈ [p.safe_l, p.safe_r]` 且 `foot_y ∈ [p.y - round(4.0 * s), p.y + round(2.0 * s)]`，直接吸附到 `p` 进入落地缓冲（`landing_ms = Some(0)`，与 `ACTION_SYSTEM.md` 统一）。
- **连续扫描防隧穿**：每拍先算 `prev_foot` 与 `next_foot`（`dt <= 0.25s`）。仅当 `vy >= 0`（向下）时，计算穿越时刻 `t_cross = (p.y - prev_foot_y) / (next_foot_y - prev_foot_y)`（相等时取 `1.0`）与插值横坐标 `x_cross = prev_foot_x + (next_foot_x - prev_foot_x) * t_cross`，查找所有满足：
  - `x_cross ∈ [p.safe_l, p.safe_r]`
  - `prev_foot_y <= p.y && next_foot_y >= p.y`
  的平台，取 **`p.y` 最小**（最先撞到的最高平台）作为落点；因 `WorkFloor` 永远存在且位于最底，必有落点（若因 `next_foot_y > work_floor_foot_y` 越界则兜底落到 `WorkFloor`）。
- **高落差与台词**：若落差 `(land_y - start_y) > round(180.0 * s)` 或 `from_struggle == true`，提高落地压扁冲量并通过 `SpeechGate` 按概率发出 `FlavorReason::Dropped`。
- **禁用窗顶地形时**：`TerrainMap` 仅含 `WorkFloor`，退化为 R9b 的精确落底行为。

## 7. 多屏、DPI、全屏与配置

- **单屏作用域**：`TerrainMap` 仅构建猫当前所在 `area`（与 `World::area()` 一致）的平台；`Jump` 与 `Walk` 绝不跨 `area` 边界。
- **跨屏与 DPI 切换**：无论是否触发 `Event::Layout`（注意**同 DPI 双屏间拖拽不会触发 `Event::Layout`**），只要检测到 `Event::Layout` 或 `World::area()` 下标变化（含 `DragEnd` 时），立即清零旧 `support` 与 `recent_surfaces` 并重建 `TerrainMap`；若此时非 `Held` 且脚下无支撑，直接转入 `Drop` 落回新 `area` 的 `WorkFloor` 或下方平台。
- **全屏低打扰**：`Perception::has_fullscreen()` 为真时（`AmbientPolicy::Quiet`）禁止自主 `Jump`，但不阻断已在进行的 `Jump`/`Drop` 落地，也不阻断因支撑消失触发的 `Drop`。
- **地面防穿窗与窗顶绕行（免打扰关闭时）**：`terrain/obstacle.rs` 与 `behavior/obstacle.rs` 基于 `perception.windows`（受 `window_terrain` 控制；关闭时不再阻挡穿窗）与紧凑身体盒（`BODY_HALF_W = 34.0`、`BODY_HEIGHT = 82.0` 逻辑 px）检测 `WorkFloor` 水平行走路径上的阻挡窗口。距离外扩窗边远于 `JUMP_TRIGGER_DIST_PX = 220.0 * s` 时以 `ApproachEdge` 钳制单步防越界；进入 `220 * s` 内时通过 `outside_jump_candidate(..., require_stable = true)` 发起 `begin_jump_plan` 跳上窗顶。若窗口不可达，则在 `StoppedAtEdge` 停住、朝向窗口并触发 `BLOCKED_GLANCE_MS = 700` 向上张望（`Walk(Nest)` 原地入睡）。若初始已落在某窗口开区间 `(l, r)` 内，仅在 `purpose != Nest && window_terrain && !recent_surfaces.visited_recently(enc.id, now)` 时自动跳上该窗，否则忽略 `enc.id` 允许走出。`ChaseCursor` 与 `ChasePeer` 经 `clamp_floor_chase_x` 钳制（`ChaseCursor` 在扑击范围外被挡时转为 `Watch` 并抬头张望）。
- **免打扰模式（`do_not_disturb`，默认 `false`）**：开启后锚定当前 `(area_idx, foot_x)`（启动时在 `runtime/init.rs` 的 `load_saved` 之后应用以保留恢复位置），在 `TerrainMap` 中隐藏 `WindowTop` 并停用 `tracked_window()` 快通道（仍保留 `perception.windows` 快照用于裁剪 `dnd_blank_span`，半径 `DND_RADIUS = 130.0` 逻辑 px）。若开启时正站在窗顶则安全 `Drop` 回 `WorkFloor`，并在落地或 `DragEnd` 后通过 `dnd_anchor_pending` 重新锚定。`Walk` 限制在 `dnd_blank_span` 内（`None` 时原地静止），同时抑制 `Jump`、`ChaseCursor`、`ChasePeer`、`Greet`、`Watch`、光标兴趣以及跨出空白区的 `Walk(Nest)`（改为原地入睡）。与 `AmbientPolicy::Quiet`、`muted` 相互独立。
- **动作协同眼神（`gaze_mode`，默认 `action`）**：`gaze/action.rs` 提供 `GazeMode::{Action, Cursor}`。`Action` 模式下忽略远处与快速移动光标；近距离光标采用滞回（`NEAR_ENTER_PX = 240.0`、`NEAR_EXIT_PX = 320.0`）与静止厌倦（`CURSOR_MOVE_EPS_PX = 6.0`、`CURSOR_BORED_MS = 3800`），其余时间优先跟随 `BehaviorState::action_gaze_hint()` 并辅以朝前偏置的轻扫视（`ActiveWindow` 25% / `Ambient` 75%）；`External`/`Point` 使用 `GAZE_SNAP_SMOOTH = 0.78`。`Cursor` 模式保留原有 55/30/15 占空比与快移吸附。
- **配置开关（`settings.toml`）**：包含 `window_terrain: bool`（默认 `true`）、`do_not_disturb: bool`（默认 `false`）、`gaze_mode: GazeMode`（默认 `action`），由 `AppSettings` 结构体级 `#[serde(default, deny_unknown_fields)]` 配合 `Default` 保持旧配置兼容。同步暴露给 `voocat settings show|set`（`--window-terrain`、`--dnd on|off`、`--gaze-mode action|cursor`）、Win32 设置面板复选框（`免打扰` `ID_DND = 205`）、热重载 `reload-settings` 与 `status --json`（`settings.*`、`dnd_span` 与 `gaze: { mode, target, point }`）。**防静默重置**：`voocat/src/settings.rs::apply_patch` 先 `load(dirs)` 保留未覆盖字段（磁盘读取失败时沿用内存 `current`，`InvalidData` 先调用 `quarantine_broken` 隔离留证）。

## 8. 跨 crate 最小接口增量

| crate | 文件 | 最小改动 |
|---|---|---|
| `whisker-core` | `terrain.rs`、`terrain/{types,arc,path,query}.rs` | `types.rs`（`SurfaceId`/`Platform`/`TrackedWindow`/`LostReason` 与坐标常量）、`arc.rs`（`FALL_G`/`JumpArc`/`solve_parabola`）、`path.rs`（`RouteQuery` 与固定容量 Dijkstra 多跳路由）、`terrain.rs`/`query.rs`（`TerrainMap` 遮挡减法、稳定门控、扫描查询与可达候选） |
| `whisker-core` | `perceive.rs` | `WindowInfo` 增加 `pub pid: u32` |
| `whisker-core` | `event.rs` | 新增 `Event::WindowTracked { id: u64, state: Option<TrackedWindow>, now: MonoMs }` |
| `whisker-core` | `terrain/obstacle.rs`、`gaze/action.rs`、`behavior/{obstacle,gaze}.rs` | 地面窗口阻挡与 `dnd_blank_span`、`outside_jump_candidate`；`GazeMode::{Action, Cursor}` 与近距滞回/厌倦；`behavior/obstacle.rs`（防穿窗裁决、追逐钳制、免打扰入口与 `route_query`）；`behavior/gaze.rs`（`gaze_override`/`action_gaze_hint`） |
| `whisker-core` | `pose.rs`、`rig.rs`、`rig/blender.rs` | 新增 `LandingSurface::{Ground, Window}` 区分地面与窗顶落地特效 |
| `whisker-core` | `behavior/`（含 `drop.rs`、`enter.rs`、`jump.rs`、`jump_exec.rs`、`jump_arc.rs`） | 新增 `Behavior::Jump`、`ActionPayload::Jump`、`WalkPurpose::JumpApproach`、`JumpArc`/`RecentSurfaces`；`home_nest` 纵坐标对齐 `floor_y`；`Sleep` 仅在 `WorkFloor` 更新 `nest` |
| `whisker-core` | `world.rs`、`world/{terrain,support,tick,pose}.rs` | 持有 `TerrainMap`、`support`、`support_rect`、`support_lost`、`window_terrain`、免打扰锚点及 `gaze_mode`；`landing_fx` 按落面分流（950ms / 340ms）；跳跃与接近阶段锁眼至落点 |
| `whisker-render` | `cat/fx.rs` | `LandingSurface::Window` 改绘冷灰细接触影线、窗缘高光与 `y <= 149.5` 对称轻触弧，无棕色泥土与扬尘 |
| `whisker-platform` | `info.rs`、`platform.rs`、`settings.rs` | 复用并 `pub use TrackedWindow`；`Platform::window_rect`；设置模型透传 `do_not_disturb` 与 `gaze_mode` |
| `whisker-platform-win` | `desktop.rs`、`platform.rs`、`settings_dialog.rs`（含 `controls.rs`/`handlers.rs`） | 入口调 `init_dpi()`；显式 `GetTopWindow`/`GW_HWNDNEXT`；`DWMWA_EXTENDED_FRAME_BOUNDS` 回退；`window_rect`；设置面板新增 `免打扰`（205）复选框 |
| `voocat` | `settings.rs`、`cli.rs`、`runtime/`、`commands/` | 新增 `window_terrain`、`do_not_disturb`、`gaze_mode`（`apply_patch` 保留旧值）；`render` 新增 `--pose landing-window`；`sim-windows --windows|--clear`、`sim-jump`；`status.rs` 输出 `support`、`platforms`、`settings.*`、`dnd_span` 与 `gaze` |

> **与 `audit/robustness` 的关系**：`audit/robustness`（`e23a8fa`）、R9b 与 R9c 均已完成实现。

## 9. US-9 躲窗后探头（R9d，进行中）

`docs/PRODUCT.md` 中的 US-9（“猫躲到窗口后面只探个头”）的核心难点是层叠遮挡而非平台站立。两条候选方案对比如下：

| 方案 | 做法 | 优点 | 缺点 / 风险 |
|---|---|---|---|
| **A. 保持 `TOPMOST` + `Canvas` 局部裁剪（已采用）** | 窗口仍置顶，在 `whisker-render` 中用目标窗口的 `DWMWA_EXTENDED_FRAME_BOUNDS` 反向裁剪猫身，只露出边缘外探出的头与前爪 | 绝不破坏 `WS_EX_TOPMOST`、不抢焦点、不与系统 Z 序打架、headless 可 100% 复现出图 | 需把裁剪矩形同步给 `on_body` 命中测试；多窗重叠边界需要精确同步（快通道 100ms 可复用） |
| **B. `SetWindowPos` 动态降 Z 序** | 临时把猫窗口插到目标窗口 `HWND` 之后 | OS 合成器原生裁剪，无延迟 | 易被其他全屏/置顶窗永久压死、失焦恢复复杂、RDP/UIA 兼容性差、难以 headless 验证 |

**当前实现进度**：方案 A 已落地于 `behavior/peek.rs`（窗后探头，含 `ID-37` 屏边探头 `PeekAnchor::ScreenEdge`）、`behavior/pass.rs`（不可跳高窗的窗后穿行/遮挡与多窗连穿快通道跟踪）以及 `whisker-render/src/scene.rs`（局部反向裁剪与阴影剪影）并同步 `on_body` 命中测试；R9d 中“窗边垂腿/探爪微动作”（`docs/IDEAS.md` ID-01）已于 `2b22ca9` 落地并于 `bad82f4` 重写。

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
| INV-T5 | **HWND 复用、瞬移护栏与遮挡隔离**：同 `id` 不同 `pid` 或位移 `> 400 * s` 触发失撑不瞬移；连续 2 次且 `>= 240ms` 转 `Drop`；快通道绝不清除 `Occluded` 原因；`window_rect` 返回 `Err` 沿用旧态 | `world` 单元测试 |
| INV-T6 | **随窗同行与缩窄**：常规平移 `<= 400 * s` 时猫保持相对偏移且不进 `Held`；窗体缩窄仍宽于 `MIN_WALK_SPAN` 时猫贴紧安全边；缩窄过小触发 `Drop` | `world` 单元测试 |
| INV-T7 | **空中/蓄力目标消失**：`Anticipation` 阶段目标消失无害回 `Idle`、起跳窗消失经 `SupportLost` 转 `Drop`；`Flight` 阶段目标消失、移走 `> 120 * s` 或抵达时偏差落在 `(24 * s, 120 * s]` 切 `Drop` 继承钳制后速度 | `world` 单元测试 |
| INV-T8 | **窗顶入睡不污染窝**：在 `WindowTop` 上 `Sleep` 后 `nest` 仍指向 `WorkFloor`；`home_nest.y == floor_y`；窗口消失后睡猫惊醒 `Drop` | `behavior` / `world` 单元测试 |
| INV-T9 | **稳定门控区分**：新出现 `< 1200ms` 的窗口不被选为自主跳跃目标，但拖拽松手 `Drop` 可立刻落上去 | `terrain` / `world` 单元测试 |
| INV-T10 | **资源有界与开关关闭**：`MAX_WINDOWS = 64`、`MAX_PLATFORMS = 64`、`GetWindow` 遍历上限 `2048`；`window_terrain = false` 时 `tracked_window()` 为 `None` 且窗上猫安全落底；`WanderFrequency::Off` 与全屏 `Quiet` 不自主跳窗 | 单元测试 + `voocat bench` |

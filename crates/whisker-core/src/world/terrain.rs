//! `World` 的窗口地形与双速随窗跟踪：慢通道重建、快通道单窗平移/瞬移护栏、失撑宽限隔离与跨屏复位。

use crate::{
    behavior::floor_y,
    perceive::WindowInfo,
    terrain::{
        COYOTE_LOST_MIN_MISSES, COYOTE_LOST_MS, JumpCandidate, JumpRoute, LostReason,
        MIN_STEP_HEIGHT, MIN_WALK_SPAN, Platform, SurfaceId, TELEPORT_GUARD_PX, TerrainMap,
        TrackedWindow, blocking_windows, dnd_blank_span, foot_off_y, foot_to_win, half_win_w,
        scale_px, unoccluded_safe_x, win_to_foot, work_floor_foot_y,
    },
};

use super::{helpers::pick_area_idx, *};

impl World {
    /// 是否启用窗口顶边单向平台与 100ms 快通道跟踪。
    pub fn window_terrain(&self) -> bool {
        self.window_terrain
    }

    /// 切换窗口顶边地形开关；关闭时若猫正站在窗顶则立刻安全 `Drop` 落回地面并停用快通道。
    pub fn set_window_terrain(&mut self, enabled: bool) -> Vec<Effect> {
        if self.window_terrain == enabled {
            return Vec::new();
        }
        self.window_terrain = enabled;
        self.terrain_recheck = false;
        let now = self.last_mono.unwrap_or_default();
        self.rebuild_terrain(now);
        if !enabled {
            self.behavior.cancel_occlusion_in_place(now);
        }
        if !enabled
            && self.onboard.is_none()
            && self.support.is_some_and(|s| !s.is_work_floor())
            && self.behavior.requires_support()
        {
            return self.enter_support_lost_drop(self.last_mono);
        }
        Vec::new()
    }

    /// 是否处于免打扰模式。
    pub fn do_not_disturb(&self) -> bool {
        self.do_not_disturb
    }

    /// 免打扰模式下围绕当前锚点的连续空白 `foot_x` 闭区间（关闭或无可用空白时返回 `None`）。
    pub fn dnd_blank_span(&self) -> Option<(i32, i32)> {
        if !self.do_not_disturb {
            return None;
        }
        let rect = self.rect();
        let idx = pick_area_idx(&self.areas, rect);
        let area = self.areas.get(idx).copied().unwrap_or(self.work);
        let anchor_fx = match self.dnd_anchor {
            Some((a, fx)) if a == idx => fx,
            _ => win_to_foot(self.pos, &rect, self.scale).x,
        };
        let blockers = blocking_windows(&self.perception.windows, area, rect, self.scale);
        dnd_blank_span(anchor_fx, &blockers, area, rect, self.scale)
    }

    /// 切换免打扰模式；开启时锁定当前位置为锚点、隐藏窗顶平台并停用快通道，若正站在窗顶则安全落回地面后重锚。
    pub fn set_do_not_disturb(&mut self, enabled: bool) -> Vec<Effect> {
        if self.do_not_disturb == enabled {
            return Vec::new();
        }
        let now = self.last_mono.unwrap_or_default();
        self.do_not_disturb = enabled;
        self.terrain_recheck = false;
        let mut effects = Vec::new();
        if enabled {
            if let Some((win_id, rx)) = self.behavior.peek_restore_info()
                && let Some(mv) = self.restore_peek_pos_if_enclosed(win_id, rx)
            {
                effects.push(mv);
            }
            let rect = self.rect();
            let idx = pick_area_idx(&self.areas, rect);
            let foot = win_to_foot(self.pos, &rect, self.scale);
            self.dnd_anchor = Some((idx, foot.x));
            self.dnd_anchor_pending = self.behavior.is_held()
                || self.behavior.current == Behavior::Drop
                || self.behavior.is_jump_in_flight();
            self.behavior.enter_do_not_disturb(now);
            let _ = self.behavior.take_peek_restore();
            self.rebuild_terrain(now);
            if self.onboard.is_none()
                && self.support.is_some_and(|s| !s.is_work_floor())
                && self.behavior.requires_support()
            {
                self.dnd_anchor_pending = true;
                effects.extend(self.enter_support_lost_drop(self.last_mono));
                return effects;
            }
        } else {
            self.dnd_anchor = None;
            self.dnd_anchor_pending = false;
            self.rebuild_terrain(now);
        }
        effects
    }

    /// 当前工作区的单向平台地形图（只读）。
    pub fn terrain(&self) -> &TerrainMap {
        &self.terrain
    }

    /// 当前绑定的脚下支撑面标识（悬空或尚未绑定时为 `None`）。
    pub fn support(&self) -> Option<SurfaceId> {
        self.support
    }

    /// 当前是否正处于支撑丢失 240ms 宽限期内（供 `status` 输出与排障）。
    pub fn support_lost(&self) -> bool {
        self.support_lost.is_some()
    }

    /// 当前绑定支撑面对应的最新平台段（供 `status` 输出与调试）。
    pub fn support_platform(&self) -> Option<Platform> {
        let id = self.support?;
        let foot = win_to_foot(self.pos, &self.rect(), self.scale);
        self.terrain.find_platform(id, foot.x)
    }

    /// 当前需要 100ms 快通道盯住的窗口句柄（空闲、禁用窗顶地形或开箱期间为 `None`）。
    pub fn tracked_window(&self) -> Option<u64> {
        if !self.window_terrain || self.do_not_disturb || self.onboard.is_some() {
            return None;
        }
        if self.behavior.is_jump_in_flight() {
            return self.behavior.jump_target_window();
        }
        if let Some(id) = self.behavior.occluded_window_id() {
            return Some(id);
        }
        if self.behavior.requires_support() {
            return self.support.and_then(SurfaceId::window_id);
        }
        None
    }

    /// 当前需 100ms 快通道跟踪的全部窗口句柄（主窗最前，含连穿窗群）。
    pub fn tracked_windows(&self) -> Vec<u64> {
        let Some(first) = self.tracked_window() else {
            return Vec::new();
        };
        if self.behavior.is_jump_in_flight() {
            return vec![first];
        }
        let ids = self.behavior.occluded_window_ids();
        if ids.is_empty() { vec![first] } else { ids }
    }

    /// 取出并清零“快通道检测到被跟踪窗在遮挡窗下方移动，需触发一次慢通道复核”的标记。
    pub fn take_terrain_recheck(&mut self) -> bool {
        std::mem::take(&mut self.terrain_recheck)
    }

    /// 清空当前支撑面绑定、旧锚点矩形与失撑宽限计数。
    pub(super) fn clear_support(&mut self) {
        self.support = None;
        self.support_rect = None;
        self.support_lost = None;
    }

    /// 兼容入口：调用 `request_jump_route` 并返回首跳候选。
    pub fn request_jump(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
    ) -> Result<JumpCandidate, &'static str> {
        self.request_jump_route(target_window_id, now)
            .map(|route| route.first())
    }

    /// 供 `sim-jump` 与调试菜单调用：无视 1200ms 稳定门控发起单跳或多跳连续路线。
    /// `target_window_id`：`Some(0)` 跳向 `WorkFloor`，`Some(id)` 跳向指定窗口，`None` 自动挑可达目标。
    pub fn request_jump_route(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
    ) -> Result<JumpRoute, &'static str> {
        self.run_jump_request(now, |b, ctx| {
            b.request_jump_route(target_window_id, now, ctx)
        })
    }

    /// 供调试菜单调用：无视 1200ms 稳定门控连跳到当前可达的最高窗口。
    pub fn request_jump_highest(&mut self, now: MonoMs) -> Result<JumpRoute, &'static str> {
        self.run_jump_request(now, |b, ctx| b.request_jump_highest(now, ctx))
    }

    fn run_jump_request<T>(
        &mut self,
        now: MonoMs,
        f: impl FnOnce(&mut BehaviorState, &crate::behavior::Context) -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        self.bump_mono(now);
        if self.onboard.is_some() {
            return Err("开箱流程中无法跳跃");
        }
        if self.do_not_disturb {
            return Err("免打扰模式已开启，无法跳跃");
        }
        if self.cover.is_active() || self.perception.password_focus {
            return Err("捂眼或密码框聚焦期间无法跳跃");
        }
        self.sync_terrain_only(false, now);
        let res = self.with_behavior(f);
        if res.is_ok() {
            self.current_rig = None;
        }
        res
    }

    /// 供调试菜单调用：向指定水平方向（负左正右）走一段，完整复用地面防穿窗与免打扰裁剪逻辑。
    pub fn request_walk(&mut self, dir: i8, now: MonoMs) -> Result<i32, &'static str> {
        self.bump_mono(now);
        if self.onboard.is_some() {
            return Err("开箱流程中无法走动");
        }
        if self.cover.is_active() || self.perception.password_focus {
            return Err("捂眼或密码框聚焦期间无法走动");
        }
        if dir == 0 {
            return Err("行走方向不能为 0");
        }
        self.sync_terrain_only(false, now);
        let res = self.with_behavior(|behavior, ctx| behavior.request_walk(dir, now, ctx));
        if res.is_ok() {
            self.current_rig = None;
        }
        res
    }

    pub(super) fn rebuild_terrain(&mut self, now: MonoMs) {
        let rect = self.rect();
        let idx = pick_area_idx(&self.areas, rect);
        let area = self.areas.get(idx).copied().unwrap_or(self.work);
        let windows = if self.window_terrain && !self.do_not_disturb {
            self.perception.windows.as_slice()
        } else {
            &[]
        };
        self.terrain
            .rebuild(idx, area, rect, safe_scale(self.scale), windows, now);
    }

    fn terrain_dims_changed(&self, area: Rect, rect: Rect, scale: f32) -> bool {
        self.terrain.area() != area
            || self.terrain.window().w != rect.w
            || self.terrain.window().h != rect.h
            || (self.terrain.scale() - scale).abs() > 1e-4
    }

    fn reset_terrain_state(&mut self, clear_history: bool) {
        self.clear_support();
        self.terrain_recheck = false;
        self.behavior.clear_recent_surfaces();
        if clear_history {
            self.terrain.clear_history();
        }
    }

    /// 跨屏或布局复位后的落地收敛：仅放行仍在空中下落的 `Drop`（180ms 落地缓冲期仍需重新绑定或下落）。
    fn settle_or_drop_after_reset(&mut self, in_flight: bool, now: Option<MonoMs>) -> Vec<Effect> {
        let airborne_drop =
            self.behavior.current == Behavior::Drop && !self.behavior.requires_support();
        if self.onboard.is_some() || self.behavior.is_held() || airborne_drop {
            return Vec::new();
        }
        let rect = self.rect();
        let area = self.area();
        if rect.y >= floor_y(&area, &rect) && !in_flight {
            self.support = Some(self.terrain.work_floor().id);
            Vec::new()
        } else {
            self.enter_support_lost_drop(now)
        }
    }

    /// 仅在跨屏、布局/窗口尺寸/缩放变化或 `force` 时重建地形；跨屏时顺带清空旧支撑与防往返历史。
    /// 返回是否发生了 `area_idx` 切换。
    pub(super) fn sync_terrain_only(&mut self, force: bool, now: MonoMs) -> bool {
        let rect = self.rect();
        let idx = pick_area_idx(&self.areas, rect);
        let area = self.areas.get(idx).copied().unwrap_or(self.work);
        let s = safe_scale(self.scale);
        if idx != self.terrain.area_idx() {
            self.reset_terrain_state(true);
            self.rebuild_terrain(now);
            return true;
        }
        if force || self.terrain_dims_changed(area, rect, s) {
            self.rebuild_terrain(now);
        }
        false
    }

    /// 同步工作区与地形；若发生跨屏且当前非 `Held`/空中 `Drop`，在悬空或飞行中切入 `Drop`，在地面则绑定 `WorkFloor`。
    pub(super) fn sync_area_and_terrain(&mut self, force: bool, now: MonoMs) -> Vec<Effect> {
        if self.sync_terrain_only(force, now) {
            return self.settle_or_drop_after_reset(self.behavior.is_jump_in_flight(), Some(now));
        }
        Vec::new()
    }

    /// `Event::Layout` 后的地形与支撑复位：跨屏、尺寸/缩放变化、原本站在窗顶或正处于跳跃飞行中时清空旧支撑与历史，
    /// 仅保留新 `WorkFloor` 等待慢通道 `terrain_recheck` 回填，并使用 `self.last_mono` 处理悬空 `Drop` 或重新绑定 `WorkFloor`。
    pub(super) fn handle_layout_terrain(
        &mut self,
        was_on_window_top: bool,
        was_in_flight: bool,
        had_support: bool,
    ) -> Vec<Effect> {
        let rect = self.rect();
        let idx = pick_area_idx(&self.areas, rect);
        let area = self.areas.get(idx).copied().unwrap_or(self.work);
        let s = safe_scale(self.scale);
        let crossed = idx != self.terrain.area_idx();
        let dims_changed = self.terrain_dims_changed(area, rect, s);
        let should_reset = crossed || dims_changed || was_on_window_top || was_in_flight;
        let now = self.last_mono.unwrap_or_default();
        if should_reset {
            self.reset_terrain_state(true);
        }
        if should_reset && self.window_terrain && !self.do_not_disturb {
            // 布局/DPI 变更瞬间不拿旧坐标快照重建窗顶平台，避免误吸回过期窗口。
            self.terrain.rebuild(idx, area, rect, s, &[], now);
            self.terrain_recheck = true;
        } else {
            self.rebuild_terrain(now);
        }
        let should_drop =
            crossed || was_on_window_top || was_in_flight || (dims_changed && had_support);
        if should_drop {
            return self.settle_or_drop_after_reset(was_in_flight, self.last_mono);
        }
        Vec::new()
    }

    /// 处理慢通道全量 Z 序窗口快照：重建地形、复核当前窗顶支撑（含遮挡清除与记录）。
    pub(super) fn handle_windows(&mut self, list: Vec<WindowInfo>) -> Vec<Effect> {
        self.perception.snapshot_windows(list);
        let now = self.last_mono.unwrap_or_default();
        let tracked_id = self.support.filter(|s| !s.is_work_floor());
        let prev_rect = self
            .support_rect
            .or_else(|| tracked_id.and_then(|id| self.terrain.window_rect_of(id)));
        let mut effects = self.sync_area_and_terrain(true, now);
        if self.onboard.is_some() || !self.window_terrain || self.do_not_disturb {
            return effects;
        }
        let Some(id) = tracked_id else {
            return effects;
        };
        if self.support != Some(id) || !self.behavior.requires_support() {
            return effects;
        }
        match self.terrain.window_rect_of(id) {
            None => self.record_support_lost(now, LostReason::MissingOrMoved, false),
            Some(new_rect) => {
                let prev = prev_rect.unwrap_or(new_rect);
                let has_above = self.terrain.has_above_occluders(id);
                if let Some(mv) = self.apply_support_rect(id, prev, new_rect, has_above, true, now)
                {
                    effects.push(mv);
                }
            }
        }
        effects.extend(self.check_support_lost_drop(now));
        effects
    }

    /// 处理 100ms 快通道单窗查询：飞行目标原位更新，或当前支撑窗随窗平移与失撑宽限推进。
    pub(super) fn handle_window_tracked(
        &mut self,
        id: u64,
        state: Option<TrackedWindow>,
        now: MonoMs,
    ) -> Vec<Effect> {
        if self.last_mono.is_some_and(|prev| now < prev) {
            return Vec::new();
        }
        self.bump_mono(now);
        if !self.window_terrain || self.do_not_disturb || self.onboard.is_some() {
            return Vec::new();
        }
        // 1. 跳跃飞行中盯目标窗：原位更新供下一拍 `tick_jump` 决定继续、贴合或中断转 Drop。
        if self.behavior.is_jump_in_flight()
            && let Some(surf @ SurfaceId::WindowTop { id: tid, pid }) = self.behavior.jump_target()
            && tid == id
        {
            match state {
                Some(tw) if tw.pid == pid && tw.visible && !tw.minimized && !tw.cloaked => {
                    let moved = self.terrain.window_rect_of(surf) != Some(tw.rect);
                    let (segs, has_above) = self.terrain.clip_tracked_window(surf, tw.rect);
                    self.terrain.apply_tracked_update(surf, tw.rect, &segs, now);
                    if moved && has_above {
                        self.terrain_recheck = true;
                    }
                }
                _ => {
                    self.terrain
                        .apply_tracked_update(surf, Rect::default(), &[], now);
                    self.terrain_recheck = true;
                }
            }
            return Vec::new();
        }
        // 1b. 探头或窗后穿行期间盯全部遮挡窗口，同步矩形并失效路由缓存。
        if let Some(pid) = self.behavior.occluded_window_pid(id) {
            match state {
                Some(tw) if tw.pid == pid && tw.visible && !tw.minimized && !tw.cloaked => {
                    match self
                        .perception
                        .windows
                        .iter_mut()
                        .find(|w| w.id == id && w.pid == pid)
                    {
                        Some(w) if w.rect != tw.rect => {
                            w.rect = tw.rect;
                            self.terrain.bump_revision();
                            self.terrain_recheck = true;
                        }
                        Some(_) => {}
                        None => self.terrain_recheck = true,
                    }
                }
                _ => {
                    self.perception
                        .windows
                        .retain(|w| !(w.id == id && w.pid == pid));
                    self.terrain.bump_revision();
                    self.terrain_recheck = true;
                }
            }
            return Vec::new();
        }
        // 2. 站立/走动/蓄力/落地缓冲期间盯当前支撑窗。
        let Some(surf @ SurfaceId::WindowTop { id: sid, pid }) = self.support else {
            return Vec::new();
        };
        if sid != id || !self.behavior.requires_support() {
            return Vec::new();
        }
        let mut effects = Vec::new();
        let Some(tw) =
            state.filter(|tw| tw.pid == pid && tw.visible && !tw.minimized && !tw.cloaked)
        else {
            self.record_support_lost(now, LostReason::MissingOrMoved, true);
            effects.extend(self.check_support_lost_drop(now));
            return effects;
        };
        let s = safe_scale(self.scale);
        let prev_rect = self
            .support_rect
            .or_else(|| self.terrain.window_rect_of(surf))
            .unwrap_or(tw.rect);
        let dx = i64::from(tw.rect.x) - i64::from(prev_rect.x);
        let dy = i64::from(tw.rect.y) - i64::from(prev_rect.y);
        let guard = i64::from(scale_px(TELEPORT_GUARD_PX, s));
        if dx.abs() > guard || dy.abs() > guard {
            self.support_rect = Some(prev_rect);
            self.record_support_lost(now, LostReason::MissingOrMoved, false);
            effects.extend(self.check_support_lost_drop(now));
            return effects;
        }
        let (segs, has_above) = self.terrain.clip_tracked_window(surf, tw.rect);
        self.terrain.apply_tracked_update(surf, tw.rect, &segs, now);
        if (dx != 0 || dy != 0 || tw.rect.w != prev_rect.w || tw.rect.h != prev_rect.h) && has_above
        {
            self.terrain_recheck = true;
        }
        if let Some(mv) = self.apply_support_rect(surf, prev_rect, tw.rect, has_above, false, now) {
            effects.push(mv);
        }
        effects.extend(self.check_support_lost_drop(now));
        effects
    }

    /// 慢/快通道共用的支撑窗校验：检查左上角瞬移、钳位后脚底位移、局部遮挡裁空与跟随平移。
    fn apply_support_rect(
        &mut self,
        id: SurfaceId,
        prev_rect: Rect,
        new_rect: Rect,
        has_above: bool,
        from_slow: bool,
        now: MonoMs,
    ) -> Option<Effect> {
        let s = safe_scale(self.scale);
        let guard = i64::from(scale_px(TELEPORT_GUARD_PX, s));
        let dx = i64::from(new_rect.x) - i64::from(prev_rect.x);
        let dy = i64::from(new_rect.y) - i64::from(prev_rect.y);
        if dx.abs() > guard || dy.abs() > guard {
            // 保留旧锚点，防止慢通道重建后紧接的快通道把猫瞬移拖走。
            self.support_rect = Some(prev_rect);
            self.record_support_lost(now, LostReason::MissingOrMoved, false);
            return None;
        }
        let rect = self.rect();
        let area = self.area();
        let cur_foot = win_to_foot(self.pos, &rect, s);
        let desired_fx =
            (i64::from(cur_foot.x) + dx).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        if let Some(p) = self.terrain.find_platform(id, desired_fx) {
            let clamped_fx = p.clamp_x(desired_fx);
            if (i64::from(clamped_fx) - i64::from(cur_foot.x)).abs() > guard {
                // 左侧被遮挡或右侧骤缩导致钳位后位移超瞬移护栏，不拖走猫。
                self.support_rect = Some(prev_rect);
                self.record_support_lost(now, LostReason::MissingOrMoved, false);
                return None;
            }
            let (unocc_l, unocc_r) = unoccluded_safe_x(new_rect, area, rect, s);
            if has_above
                && desired_fx >= unocc_l
                && desired_fx <= unocc_r
                && !p.contains_x(desired_fx)
            {
                // 窗口未缩窄且未触屏边，但脚下局部被上方窗口裁空：按遮挡失撑而非横移躲开。
                self.support_rect = Some(prev_rect);
                if !from_slow {
                    self.terrain_recheck = true;
                }
                self.record_support_lost(now, LostReason::Occluded, false);
                return None;
            }
            // 慢通道证实窗口可见：允许清除任意原因（含 Occluded）；快通道仅能清除 MissingOrMoved。
            if from_slow
                || self
                    .support_lost
                    .is_some_and(|l| l.reason == LostReason::MissingOrMoved)
            {
                self.support_lost = None;
            }
            self.support_rect = Some(new_rect);
            self.follow_platform(p, dx, desired_fx)
        } else {
            let reason = self.classify_empty_window(new_rect, has_above);
            if !from_slow && reason == LostReason::Occluded {
                self.terrain_recheck = true;
            }
            self.record_support_lost(now, reason, false);
            None
        }
    }

    fn classify_empty_window(&self, rect: Rect, has_above: bool) -> LostReason {
        if !has_above || rect.w <= 0 || rect.h <= 0 {
            return LostReason::MissingOrMoved;
        }
        let s = safe_scale(self.scale);
        let area = self.area();
        let win = self.rect();
        let min_y = area.y.saturating_add(foot_off_y(s));
        let max_y = work_floor_foot_y(&area, &win, s).saturating_sub(scale_px(MIN_STEP_HEIGHT, s));
        let (safe_l, safe_r) = unoccluded_safe_x(rect, area, win, s);
        if rect.y < min_y
            || rect.y > max_y
            || safe_r.saturating_sub(safe_l) < scale_px(MIN_WALK_SPAN, s)
        {
            LostReason::MissingOrMoved
        } else {
            LostReason::Occluded
        }
    }

    fn follow_platform(&mut self, p: Platform, dx: i64, desired_fx: i32) -> Option<Effect> {
        let s = safe_scale(self.scale);
        let rect = self.rect();
        let area = self.area();
        let new_fx = p.clamp_x(desired_fx);
        let new_win = clamp_point(foot_to_win(Point::new(new_fx, p.y), &rect, s), &area, &rect);
        let hw = half_win_w(&rect);
        let min_wx = p.safe_l.saturating_sub(hw);
        let max_wx = p.safe_r.saturating_sub(hw).max(min_wx);
        let dx_i32 = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        self.behavior
            .shift_walk_target(dx_i32, min_wx, max_wx, new_win.y);
        if new_win != self.pos {
            self.pos = new_win;
            Some(Effect::MoveWindow { pos: new_win })
        } else {
            None
        }
    }

    pub(super) fn record_support_lost(&mut self, now: MonoMs, reason: LostReason, vanished: bool) {
        self.support_lost = match self.support_lost {
            Some(prev) => {
                // `Occluded` 优先级高于 `MissingOrMoved`，避免快通道把遮挡原因降级后误清除。
                let merged = if prev.reason == LostReason::Occluded {
                    LostReason::Occluded
                } else {
                    reason
                };
                // 同一 `mono` 上快慢通道叠加只计一次观测，防止单拍抖动直接打满 `COYOTE_LOST_MIN_MISSES`。
                let newer = now > prev.last_mono;
                Some(SupportLost {
                    since: prev.since,
                    last_mono: if newer { now } else { prev.last_mono },
                    count: if newer {
                        prev.count.saturating_add(1)
                    } else {
                        prev.count
                    },
                    reason: merged,
                    vanished: if newer {
                        vanished
                    } else {
                        prev.vanished || vanished
                    },
                })
            }
            None => Some(SupportLost {
                since: now,
                last_mono: now,
                count: 1,
                reason,
                vanished,
            }),
        };
    }

    /// 检查双门控失撑宽限（连续 `>= 2` 次且持续 `>= 240ms`）；触发时清空计划并切入 `Drop(vy=0)`。
    pub(super) fn check_support_lost_drop(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.onboard.is_some() || !self.behavior.requires_support() {
            self.support_lost = None;
            return Vec::new();
        }
        if let Some(lost) = self.support_lost
            && lost.count >= COYOTE_LOST_MIN_MISSES
            && now >= lost.since
            && now.0.saturating_sub(lost.since.0) >= COYOTE_LOST_MS
        {
            return self.enter_support_lost_drop(Some(now));
        }
        Vec::new()
    }

    pub(super) fn enter_support_lost_drop(&mut self, now: Option<MonoMs>) -> Vec<Effect> {
        let lost = self.support.take().filter(|s| !s.is_work_floor());
        let prev_support_rect = self.support_rect.take();
        let lost_state = self.support_lost.take();
        // 仅当 `terrain` 仍停留在旧锚点矩形时才撤掉旧段；若慢通道已将窗重建到瞬移后的新位置，保留新位置防隧穿。
        if let Some(id) = lost {
            let cur_rect = self.terrain.window_rect_of(id);
            if cur_rect.is_some() && prev_support_rect.is_none_or(|prev| cur_rect == Some(prev)) {
                if lost_state.is_some_and(|l| l.vanished) {
                    let ts = now.or(self.last_mono).unwrap_or_default();
                    self.terrain
                        .apply_tracked_update(id, Rect::default(), &[], ts);
                } else {
                    self.terrain.clear_window_segments(id);
                }
            }
            if self.window_terrain {
                self.terrain_recheck = true;
            }
        }
        let rect = self.rect();
        let scale = safe_scale(self.scale);
        let mut effects = Vec::new();
        if let Some((snap_pos, landed)) = self.behavior.start_drop(now, rect, &self.terrain, scale)
        {
            self.finish_immediate_drop(snap_pos, landed, now, &mut effects);
        }
        effects
    }

    /// `World::restore` 或开箱结束后的支撑校准：若位置高于 `WorkFloor` 且不在任何平台吸附带内，切入 `Drop` 避免滞空。
    pub(super) fn calibrate_support_after_restore(&mut self) {
        self.reset_terrain_state(false);
        let now = self.last_mono.unwrap_or_default();
        self.sync_terrain_only(true, now);
        let rect = self.rect();
        let s = safe_scale(self.scale);
        let foot = win_to_foot(self.pos, &rect, s);
        let wf = self.terrain.work_floor();
        if foot.y >= wf.y {
            self.support = Some(wf.id);
        } else if let Some(p) = self.terrain.snap_on_entry(foot) {
            self.support = Some(p.id);
            self.support_rect = self.terrain.window_rect_of(p.id);
            let snapped = self.clamped(foot_to_win(Point::new(p.clamp_x(foot.x), p.y), &rect, s));
            self.pos = snapped;
            self.prev_pos = snapped;
        } else if self.onboard.is_none() {
            // 上方已排除 `foot.y >= wf.y` 与 `snap_on_entry`，此处必定进入悬空 `Drop`。
            let _ = self
                .behavior
                .start_drop(self.last_mono, rect, &self.terrain, s);
        }
    }
}

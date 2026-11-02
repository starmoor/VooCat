//! `World` 的窗口地形开关、跳跃/行走命令、慢通道重建与布局复位。

use crate::{
    geom::floor_y,
    terrain::{
        JumpCandidate, JumpRoute, Platform, SurfaceId, TerrainMap, blocking_windows,
        dnd_blank_span, win_to_foot,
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

    /// 清空当前支撑面绑定、旧锚点矩形、失撑宽限计数与随窗稳身脉冲。
    pub(super) fn clear_support(&mut self) {
        self.support = None;
        self.support_rect = None;
        self.support_lost = None;
        self.platform_sway = 0.0;
    }

    /// 兼容入口：调用 `request_jump_route` 并返回首跳候选。
    pub fn request_jump(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
    ) -> Result<JumpCandidate, crate::behavior::JumpRejectReason> {
        self.request_jump_route(target_window_id, now)
            .map(|route| route.first())
    }

    /// 供 `sim-jump` 与调试菜单调用：无视 1200ms 稳定门控发起单跳或多跳连续路线。
    /// `target_window_id`：`Some(0)` 跳向 `WorkFloor`，`Some(id)` 跳向指定窗口，`None` 自动挑可达目标。
    pub fn request_jump_route(
        &mut self,
        target_window_id: Option<u64>,
        now: MonoMs,
    ) -> Result<JumpRoute, crate::behavior::JumpRejectReason> {
        self.run_jump_request(now, |b, ctx| {
            b.request_jump_route(target_window_id, now, ctx)
        })
    }

    /// 供调试菜单调用：无视 1200ms 稳定门控连跳到当前可达的最高窗口。
    pub fn request_jump_highest(
        &mut self,
        now: MonoMs,
    ) -> Result<JumpRoute, crate::behavior::JumpRejectReason> {
        self.run_jump_request(now, |b, ctx| b.request_jump_highest(now, ctx))
    }

    /// 供调试面板调用：无视 1200ms 稳定门控按方向跳上或跳下（`up == false` 优先较低窗顶）。
    pub fn request_jump_direction(
        &mut self,
        up: bool,
        now: MonoMs,
    ) -> Result<JumpRoute, crate::behavior::JumpRejectReason> {
        self.run_jump_request(now, |b, ctx| b.request_jump_direction(up, now, ctx))
    }

    fn run_jump_request<T>(
        &mut self,
        now: MonoMs,
        f: impl FnOnce(
            &mut BehaviorState,
            &crate::behavior::Context,
        ) -> Result<T, crate::behavior::JumpRejectReason>,
    ) -> Result<T, crate::behavior::JumpRejectReason> {
        use crate::behavior::JumpRejectReason;
        self.bump_mono(now);
        if self.depart.is_some() {
            return Err(JumpRejectReason::Departing);
        }
        if self.onboard.is_some() {
            return Err(JumpRejectReason::Onboard);
        }
        if self.do_not_disturb {
            return Err(JumpRejectReason::DoNotDisturb);
        }
        if self.cover.is_active() || self.perception.password_focus {
            return Err(JumpRejectReason::PrivacyCover);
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
        if self.depart.is_some() {
            return Err("退出演出期间无法走动");
        }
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

    pub(super) fn reset_terrain_state(&mut self, clear_history: bool) {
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
}

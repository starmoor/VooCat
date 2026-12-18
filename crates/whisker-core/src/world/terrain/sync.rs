//! `World` 的慢通道地形重建、跨屏同步、布局复位与落地收敛辅助。

use crate::geom::floor_y;

use super::super::{Behavior, Effect, MonoMs, Rect, World, helpers::pick_area_idx, safe_scale};

impl World {
    pub(in crate::world) fn rebuild_terrain(&mut self, now: MonoMs) {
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

    pub(in crate::world) fn reset_terrain_state(&mut self, clear_history: bool) {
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
    pub(in crate::world) fn sync_terrain_only(&mut self, force: bool, now: MonoMs) -> bool {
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
    pub(in crate::world) fn sync_area_and_terrain(
        &mut self,
        force: bool,
        now: MonoMs,
    ) -> Vec<Effect> {
        if self.sync_terrain_only(force, now) {
            return self.settle_or_drop_after_reset(self.behavior.is_jump_in_flight(), Some(now));
        }
        Vec::new()
    }

    /// `Event::Layout` 后的地形与支撑复位：跨屏、尺寸/缩放变化、原本站在窗顶或正处于跳跃飞行中时清空旧支撑与历史，
    /// 仅保留新 `WorkFloor` 等待慢通道 `terrain_recheck` 回填，并使用 `self.last_mono` 处理悬空 `Drop` 或重新绑定 `WorkFloor`。
    pub(in crate::world) fn handle_layout_terrain(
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

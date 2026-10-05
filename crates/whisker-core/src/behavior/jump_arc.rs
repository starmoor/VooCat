//! 跳跃抛物线求解与防往返记录：重标定重力精确 `f64` 抛物线、安全时间钳制与 4 槽 LRU 近期平台表。

use crate::{
    terrain::{SurfaceId, foot_off_y},
    time::MonoMs,
};

use super::{FALL_G, JumpArc, Point, safe_scale};

const JUMP_MIN_T: f64 = 0.22;
const JUMP_MAX_T: f64 = 0.85;
const RECENT_SURFACE_SLOTS: usize = 4;
const RECENT_SURFACE_WINDOW_MS: u64 = 60_000;

impl JumpArc {
    fn clamp_t(self, t_sec: f64) -> f64 {
        let dur = if self.duration.is_finite() && self.duration > 0.0 {
            self.duration
        } else {
            0.0
        };
        if t_sec.is_finite() {
            t_sec.clamp(0.0, dur)
        } else if t_sec.is_sign_positive() {
            dur
        } else {
            0.0
        }
    }

    /// 采样飞行 `t_sec` 秒时的脚底物理像素坐标（对负值/非有限时长与参数做安全钳制）。
    pub fn sample(self, t_sec: f64) -> (f64, f64) {
        let t = self.clamp_t(t_sec);
        let vx = if self.vx.is_finite() { self.vx } else { 0.0 };
        let vy0 = if self.vy0.is_finite() { self.vy0 } else { 0.0 };
        let g = if self.g.is_finite() { self.g } else { 0.0 };
        (
            f64::from(self.p0.x) + vx * t,
            f64::from(self.p0.y) + vy0 * t + 0.5 * g * t * t,
        )
    }

    /// 采样飞行 `t_sec` 秒时的竖直速度（物理像素/秒，向下为正）。
    pub fn vy_at(self, t_sec: f64) -> f64 {
        let t = self.clamp_t(t_sec);
        let vy0 = if self.vy0.is_finite() { self.vy0 } else { 0.0 };
        let g = if self.g.is_finite() { self.g } else { 0.0 };
        vy0 + g * t
    }
}

/// 精确保顶点钳制时长抛物线求解（全程 `f64`）：保证 `y(t1) == apex_y >= min_apex_y` 且 `y(T) == p1.y`。
pub fn solve_parabola(p0: Point, p1: Point, area_y: i32, scale: f32) -> Option<JumpArc> {
    let s = f64::from(safe_scale(scale));
    let p0x = f64::from(p0.x);
    let p0y = f64::from(p0.y);
    let p1x = f64::from(p1.x);
    let p1y = f64::from(p1.y);
    let apex_margin = (24.0 + 0.12 * (p1x - p0x).abs() / s).clamp(24.0, 56.0) * s;
    let min_apex_y = f64::from(area_y.saturating_add(foot_off_y(scale)));
    let apex_y = (p0y.min(p1y) - apex_margin).max(min_apex_y);
    let h1 = p0y - apex_y;
    let h2 = p1y - apex_y;
    if p1y <= p0y {
        if !(h1 > 0.0 && h2 > 0.0) {
            return None;
        }
    } else if !(h1 >= 0.0 && h2 >= 0.0 && h1 + h2 > 0.0) {
        return None;
    }
    let g0 = f64::from(FALL_G) * s;
    let sh1 = h1.sqrt();
    let sh2 = h2.sqrt();
    let t_raw = (2.0 * h1 / g0).sqrt() + (2.0 * h2 / g0).sqrt();
    if !t_raw.is_finite() || t_raw <= 0.0 {
        return None;
    }
    let duration = t_raw.clamp(JUMP_MIN_T, JUMP_MAX_T);
    let r = t_raw / duration;
    let g = g0 * r * r;
    let t1 = if h1 == 0.0 {
        0.0
    } else {
        duration * sh1 / (sh1 + sh2)
    };
    let vy0 = -g * t1;
    let vx = (p1x - p0x) / duration;
    if !vx.is_finite() || !vy0.is_finite() || !g.is_finite() {
        return None;
    }
    Some(JumpArc {
        p0,
        p1,
        apex_y,
        t1,
        duration,
        vx,
        vy0,
        g,
    })
}

/// 定长 4 槽 LRU 防乒乓往返记录：60 秒内曾落过的平台在自主跳跃抽样中权重乘 `0.2`，满槽时淘汰最久未访槽位。
#[derive(Debug, Clone, Default)]
pub(super) struct RecentSurfaces {
    slots: [Option<(SurfaceId, MonoMs)>; RECENT_SURFACE_SLOTS],
}

impl RecentSurfaces {
    pub fn record(&mut self, id: SurfaceId, now: MonoMs) {
        if let Some((_, ts)) = self.slots.iter_mut().flatten().find(|(sid, _)| *sid == id) {
            *ts = now;
            return;
        }
        if let Some(empty) = self.slots.iter_mut().find(|s| s.is_none()) {
            *empty = Some((id, now));
            return;
        }
        if let Some((idx, _)) = self
            .slots
            .iter()
            .enumerate()
            .min_by_key(|(_, s)| s.map_or(0, |(_, ts)| ts.0))
        {
            self.slots[idx] = Some((id, now));
        }
    }

    pub fn visited_recently(&self, id: SurfaceId, now: MonoMs) -> bool {
        self.slots.iter().any(|slot| {
            slot.is_some_and(|(sid, ts)| {
                sid == id && now >= ts && now.0.saturating_sub(ts.0) < RECENT_SURFACE_WINDOW_MS
            })
        })
    }

    pub fn clear(&mut self) {
        self.slots = [None; RECENT_SURFACE_SLOTS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_surfaces_evicts_oldest_timestamp_lru() {
        let mut r = RecentSurfaces::default();
        let ids: Vec<SurfaceId> = (1..=5)
            .map(|id| SurfaceId::WindowTop { id, pid: 1 })
            .collect();
        for (i, &id) in ids[..4].iter().enumerate() {
            r.record(id, MonoMs((i as u64 + 1) * 1000));
        }
        // 刷新最早的 id=1，此时最久未访变为 id=2。
        r.record(ids[0], MonoMs(5000));
        r.record(ids[4], MonoMs(6000));
        assert!(r.visited_recently(ids[0], MonoMs(7000)));
        assert!(!r.visited_recently(ids[1], MonoMs(7000)));
        assert!(r.visited_recently(ids[4], MonoMs(7000)));
    }
}

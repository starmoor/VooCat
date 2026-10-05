//! 地形查询：稳定门控判定、下落起落瞬时吸附、连续单向防隧穿扫描与跳跃包络可达候选规划。

use super::*;

/// 开发期开关：为 `true` 时忽略体重与肌肉量浮动，统一使用固定基准跳跃包络 `JumpEnvelope::DEV_FIXED`。
pub const USE_FIXED_DEV_ENVELOPE: bool = true;

/// 单跳可达包络（逻辑像素），支持按体重与肌肉量调制。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpEnvelope {
    pub up_max_y: f32,
    pub up_max_dx: f32,
    pub hop_min_dx: f32,
    pub hop_max_dx: f32,
    pub down_max_y: f32,
    pub down_max_dx: f32,
}

impl JumpEnvelope {
    /// 开发期固定包络，与 `JUMP_UP_MAX_Y` 等默认常量严格一致。
    pub const DEV_FIXED: Self = Self {
        up_max_y: JUMP_UP_MAX_Y,
        up_max_dx: JUMP_UP_MAX_DX,
        hop_min_dx: HOP_MIN_DX,
        hop_max_dx: HOP_MAX_DX,
        down_max_y: JUMP_DOWN_MAX_Y,
        down_max_dx: JUMP_DOWN_MAX_DX,
    };

    /// 按体重（千克，基准 4.5）与肌肉量（0..100，基准 35.0）计算跳跃包络；非有限值回退到基准。
    pub fn from_body(body_weight_kg: f32, muscle: f32) -> Self {
        let weight = if body_weight_kg.is_finite() {
            body_weight_kg.clamp(1.5, 12.0)
        } else {
            4.5
        };
        let mus = if muscle.is_finite() {
            muscle.clamp(0.0, 100.0)
        } else {
            35.0
        };
        let muscle_bonus = (mus - 35.0) * 0.0045;
        let weight_penalty = (weight - 4.5) * 0.065;
        let factor = (1.0 + muscle_bonus - weight_penalty).clamp(0.72, 1.28);
        let down_y_factor = (1.0 + (factor - 1.0) * 0.5).clamp(0.82, 1.15);
        Self {
            up_max_y: (JUMP_UP_MAX_Y * factor).max(MIN_STEP_HEIGHT + 1.0),
            up_max_dx: (JUMP_UP_MAX_DX * factor).max(HOP_MIN_DX),
            hop_min_dx: HOP_MIN_DX,
            hop_max_dx: (HOP_MAX_DX * factor).max(HOP_MIN_DX),
            down_max_y: (JUMP_DOWN_MAX_Y * down_y_factor).max(MIN_STEP_HEIGHT + 1.0),
            down_max_dx: (JUMP_DOWN_MAX_DX * factor).max(HOP_MIN_DX),
        }
    }

    /// 返回当前生效的跳跃包络（受 `USE_FIXED_DEV_ENVELOPE` 控制）。
    pub fn effective(body_weight_kg: f32, muscle: f32) -> Self {
        if USE_FIXED_DEV_ENVELOPE {
            Self::DEV_FIXED
        } else {
            Self::from_body(body_weight_kg, muscle)
        }
    }
}

impl Default for JumpEnvelope {
    fn default() -> Self {
        Self::DEV_FIXED
    }
}

impl TerrainMap {
    /// 某平台在 `now` 是否已过 `SURFACE_STABLE_MS` 稳定门控（`WorkFloor` 恒为稳定）。
    pub fn is_stable(&self, p: &Platform, now: MonoMs) -> bool {
        p.id.is_work_floor()
            || (now >= p.stable_since
                && now.0.saturating_sub(p.stable_since.0) >= SURFACE_STABLE_MS)
    }

    /// 检查平台是否满足自主跳跃目标要求（顶空净空 + 可选稳定门控）。
    pub fn is_jump_target_allowed(&self, p: &Platform, now: MonoMs, require_stable: bool) -> bool {
        if p.id.is_work_floor() {
            return true;
        }
        let s = self.scale();
        let min_jump_y = self
            .area
            .y
            .saturating_add(foot_off_y(s))
            .saturating_add(scale_px(APEX_CLEARANCE, s));
        if p.y < min_jump_y {
            return false;
        }
        !require_stable || self.is_stable(p, now)
    }

    /// 进入 `Drop` 时的起落瞬时吸附。
    /// 调用方须先保证当前竖直速度 `vy >= 0.0`（上升阶段不应吸附）。
    pub fn snap_on_entry(&self, foot: Point) -> Option<Platform> {
        let s = self.scale();
        let above = scale_px(SNAP_ABOVE_PX, s);
        let below = scale_px(SNAP_BELOW_PX, s);
        self.platforms
            .iter()
            .copied()
            .filter(|p| {
                p.contains_x(foot.x)
                    && foot.y >= p.y.saturating_sub(above)
                    && foot.y <= p.y.saturating_add(below)
            })
            .min_by_key(|p| {
                (
                    (i64::from(foot.y) - i64::from(p.y)).abs(),
                    p.y,
                    p.id.is_work_floor(),
                    p.seg,
                )
            })
    }

    /// 连续单向扫描（仅向下 `next_foot.y >= prev_foot.y`）：返回最先撞到的最高平台及交点 `foot_x`。
    /// 调用方须先保证 `vy >= 0.0`；若返回 `None` 且 `next_foot.y > self.work_floor().y`，
    /// 须由调用方兜底落到 `self.work_floor()`（例如任务栏上移导致起落已在地面下方时）。
    pub fn sweep_landing(&self, prev_foot: Point, next_foot: Point) -> Option<(i32, Platform)> {
        if next_foot.y < prev_foot.y {
            return None;
        }
        let dy = (i64::from(next_foot.y) - i64::from(prev_foot.y)) as f64;
        let dx = (i64::from(next_foot.x) - i64::from(prev_foot.x)) as f64;
        self.platforms
            .iter()
            .copied()
            .filter_map(|p| {
                if prev_foot.y > p.y || next_foot.y < p.y {
                    return None;
                }
                let t = if dy == 0.0 {
                    1.0
                } else {
                    (i64::from(p.y) - i64::from(prev_foot.y)) as f64 / dy
                };
                let x_cross = (f64::from(prev_foot.x) + dx * t).round() as i32;
                p.contains_x(x_cross).then_some((x_cross, p))
            })
            .min_by_key(|(_, p)| (p.y, p.id.is_work_floor(), p.seg))
    }

    /// 使用默认固定包络计算从 `cur` 出发的全部合法 1-hop 跳跃候选（确定性无抖动）。
    pub fn reachable_jumps(
        &self,
        cur: &Platform,
        cur_foot_x: i32,
        now: MonoMs,
        require_stable: bool,
        prefer_x: Option<i32>,
    ) -> Vec<JumpCandidate> {
        self.reachable_jumps_with_envelope(
            cur,
            cur_foot_x,
            now,
            require_stable,
            prefer_x,
            JumpEnvelope::DEV_FIXED,
        )
    }

    /// 按指定跳跃包络 `env` 计算从当前支撑段 `cur` 出发的全部合法 1-hop 跳跃候选（确定性无抖动）。
    /// 若给出 `prefer_x`（如窗顶犯困想跳向窝附近），优先尝试靠近 `prefer_x` 的起落点对。
    /// 调用方在自主跳跃时可按 `±JUMP_LAND_JITTER * scale` 对 `land_x` 施加抖动，但须夹回 `[dst.safe_l, dst.safe_r]`
    /// 并用 `classify_jump_with_envelope` 复检，避免把贴边 `dx` 推出合法包络。
    pub fn reachable_jumps_with_envelope(
        &self,
        cur: &Platform,
        cur_foot_x: i32,
        now: MonoMs,
        require_stable: bool,
        prefer_x: Option<i32>,
        env: JumpEnvelope,
    ) -> Vec<JumpCandidate> {
        let s = f64::from(self.scale());
        let min_apex_y = self.area.y.saturating_add(foot_off_y(self.scale()));
        let mut out = Vec::new();
        for dst in &self.platforms {
            if dst.id == cur.id && dst.seg == cur.seg {
                continue;
            }
            if !self.is_jump_target_allowed(dst, now, require_stable) {
                continue;
            }
            // 向高处或等高跳跃要求 h1 > 0（防贴顶 246*s 窗向上/平跳出现零拱高）。
            if dst.y <= cur.y && cur.y <= min_apex_y {
                continue;
            }
            let same_surface = dst.id == cur.id;
            let contiguous = is_contiguous(*cur, *dst);
            let up = (i64::from(cur.y) - i64::from(dst.y)) as f64 / s;
            if let Some((takeoff_x, land_x, kind)) = pick_jump_pair_with_envelope(
                cur,
                dst,
                cur_foot_x,
                prefer_x,
                s,
                up,
                same_surface,
                contiguous,
                env,
            ) {
                out.push(JumpCandidate {
                    kind,
                    target: dst.id,
                    target_seg: dst.seg,
                    takeoff_x,
                    land_x,
                    land_y: dst.y,
                });
            }
        }
        out
    }
}

/// 判断两段平台是否属于同一 `SurfaceId` 且原始水平区间相邻或重叠（`<= 1px` 误差）。
pub fn is_contiguous(a: Platform, b: Platform) -> bool {
    a.id == b.id && b.raw_l <= a.raw_r.saturating_add(1) && a.raw_l <= b.raw_r.saturating_add(1)
}

/// 根据逻辑高度差 `up_logical = (cur.y - dst.y) / scale` 返回跳跃类型及合法水平位移 `(min_dx, max_dx)`。
fn jump_envelope(up_logical: f64, env: JumpEnvelope) -> Option<(JumpKind, f64, f64)> {
    if !up_logical.is_finite() {
        return None;
    }
    let min_step = f64::from(MIN_STEP_HEIGHT);
    if up_logical > min_step && up_logical <= f64::from(env.up_max_y) {
        Some((JumpKind::JumpUp, 0.0, f64::from(env.up_max_dx)))
    } else if up_logical.abs() <= min_step {
        Some((
            JumpKind::HopAcross,
            f64::from(env.hop_min_dx),
            f64::from(env.hop_max_dx),
        ))
    } else if up_logical >= -f64::from(env.down_max_y) && up_logical < -min_step {
        Some((JumpKind::JumpDown, 0.0, f64::from(env.down_max_dx)))
    } else {
        None
    }
}

/// 按默认固定包络分类 1-hop 跳跃类型；落在包络外返回 `None`。
pub fn classify_jump(
    dx_logical: f64,
    up_logical: f64,
    same_surface: bool,
    contiguous: bool,
) -> Option<JumpKind> {
    classify_jump_with_envelope(
        dx_logical,
        up_logical,
        same_surface,
        contiguous,
        JumpEnvelope::DEV_FIXED,
    )
}

/// 按指定跳跃包络 `env` 分类 1-hop 跳跃类型；落在包络外返回 `None`。
pub fn classify_jump_with_envelope(
    dx_logical: f64,
    up_logical: f64,
    same_surface: bool,
    contiguous: bool,
    env: JumpEnvelope,
) -> Option<JumpKind> {
    if !dx_logical.is_finite() || dx_logical < 0.0 {
        return None;
    }
    let (kind, min_dx, max_dx) = jump_envelope(up_logical, env)?;
    if dx_logical < min_dx || dx_logical > max_dx {
        return None;
    }
    if kind == JumpKind::HopAcross && same_surface && contiguous {
        return None;
    }
    Some(kind)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pick_jump_pair_with_envelope(
    cur: &Platform,
    dst: &Platform,
    cur_foot_x: i32,
    prefer_x: Option<i32>,
    scale: f64,
    up: f64,
    same_surface: bool,
    contiguous: bool,
    env: JumpEnvelope,
) -> Option<(i32, i32, JumpKind)> {
    if cur.safe_l > cur.safe_r || dst.safe_l > dst.safe_r {
        return None;
    }
    let (kind, min_dx_log, max_dx_log) = jump_envelope(up, env)?;
    if kind == JumpKind::HopAcross && same_surface && contiguous {
        return None;
    }
    let eval = |tx: i32, lx: i32| -> Option<(i32, i32, JumpKind)> {
        let dx = (i64::from(lx) - i64::from(tx)).abs() as f64 / scale;
        classify_jump_with_envelope(dx, up, same_surface, contiguous, env).map(|k| (tx, lx, k))
    };
    if let Some(px) = prefer_x {
        let lx = dst.clamp_x(px);
        let tx = cur.clamp_x(lx);
        if let Some(hit) = eval(tx, lx) {
            return Some(hit);
        }
        // 偏好点超出单跳水平上限时，沿偏好方向夹紧到当前高度差允许的最远落点。
        let max_dx = (max_dx_log * scale).floor() as i64;
        let stepped = i64::from(lx)
            .clamp(i64::from(tx) - max_dx, i64::from(tx) + max_dx)
            .clamp(i64::from(dst.safe_l), i64::from(dst.safe_r)) as i32;
        if let Some(hit) = eval(tx, stepped) {
            return Some(hit);
        }
    }
    let overlap_l = cur.safe_l.max(dst.safe_l);
    let overlap_r = cur.safe_r.min(dst.safe_r);
    if overlap_l <= overlap_r {
        let anchor = prefer_x.unwrap_or(cur_foot_x).clamp(overlap_l, overlap_r);
        if let Some(hit) = eval(anchor, anchor) {
            return Some(hit);
        }
        // `HopAcross` 要求至少 `HOP_MIN_DX` 水平距离：在两区间平移交集中找离 `anchor` 最近的合法点对。
        let md_f = (min_dx_log * scale).ceil();
        if md_f > (i64::from(i32::MAX) - i64::from(i32::MIN)) as f64 {
            return None;
        }
        let md = md_f as i64;
        let goal = i64::from(prefer_x.unwrap_or(cur_foot_x));
        let mut best: Option<(i32, i32, JumpKind)> = None;
        for signed_dx in [md, -md] {
            let lo = i64::from(cur.safe_l).max(i64::from(dst.safe_l) - signed_dx);
            let hi = i64::from(cur.safe_r).min(i64::from(dst.safe_r) - signed_dx);
            if lo > hi {
                continue;
            }
            let tx = i64::from(anchor).clamp(lo, hi);
            let lx = tx + signed_dx;
            if let Some(hit) = eval(tx as i32, lx as i32) {
                let key = |h: (i32, i32, JumpKind)| {
                    (
                        (i64::from(h.0) - i64::from(cur_foot_x)).abs(),
                        (i64::from(h.1) - goal).abs(),
                        h.0,
                    )
                };
                if best.is_none_or(|b| key(hit) < key(b)) {
                    best = Some(hit);
                }
            }
        }
        return best;
    }
    let (tx, lx) = if cur.safe_r < dst.safe_l {
        (cur.safe_r, dst.safe_l)
    } else {
        (cur.safe_l, dst.safe_r)
    };
    eval(tx, lx)
}

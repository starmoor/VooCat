//! 遇高窗穿行实验模式：定义穿行/遮挡样式枚举与地面窗后穿行几何规划辅助。
//! 子模块导航：运行时遮挡跟踪与步进 `runtime`。

mod runtime;

use crate::{
    geom::Rect,
    terrain::{BlockingWindow, SurfaceId, half_win_w, padded_blocker_x},
};

use super::{Behavior, Context, geom::grounded_bounds, safe_scale};

/// 脚底位于窗后遮挡区间内的行走速度倍率，让穿窗过渡更干脆。
pub(super) const PASS_SPEED_MULT: f32 = 1.45;
/// 地面行走距不可跳障碍窗边缘进入该逻辑距离后，才正式发起窗后穿行。
pub(super) const PASS_TRIGGER_DIST_PX: f32 = 24.0;
/// 对侧无完整落脚出口时，是否默认允许钻入窗后并停驻（仅驻留内存的实验开关）。
pub const DEFAULT_ALLOW_PASS_WITHOUT_EXIT: bool = true;

/// 判断指定行为是否允许在已进入窗后区间时继续保持遮挡停驻。
pub(super) fn allows_sheltered_pass(behavior: Behavior) -> bool {
    !matches!(
        behavior,
        Behavior::Held | Behavior::Drop | Behavior::Jump | Behavior::Peek
    )
}

/// 遇不可跳高窗时的穿行实验模式（仅驻留内存，默认窗后阴影）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowPassMode {
    /// 停在窗口边缘阻挡（维持既有探头与抬头逻辑）。
    Block,
    /// 直接从窗口前方走过。
    Front,
    /// 从窗口后方隐藏穿过并在对面走出。
    BehindHide,
    /// 从窗口后方穿过，遮挡部分显示淡淡暗影轮廓（默认，类似窗帘后）。
    #[default]
    BehindShadow,
}

impl WindowPassMode {
    pub const ALL: [Self; 4] = [
        Self::Block,
        Self::Front,
        Self::BehindHide,
        Self::BehindShadow,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Block => 0,
            Self::Front => 1,
            Self::BehindHide => 2,
            Self::BehindShadow => 3,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Front,
            2 => Self::BehindHide,
            3 => Self::BehindShadow,
            _ => Self::Block,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Block => "阻挡",
            Self::Front => "窗前过",
            Self::BehindHide => "窗后隐藏",
            Self::BehindShadow => "窗后阴影",
        }
    }

    pub const fn behind_style(self) -> Option<OccluderStyle> {
        match self {
            Self::BehindHide => Some(OccluderStyle::Hide),
            Self::BehindShadow => Some(OccluderStyle::Shadow),
            Self::Block | Self::Front => None,
        }
    }
}

/// 窗口遮挡猫身体像素的合成方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OccluderStyle {
    /// 清零为全透明（用于探头与窗后隐藏）。
    Hide,
    /// 转为淡暗剪影（用于窗后阴影，像素仍保持点击穿透）。
    Shadow,
}

/// 当前生效的遮挡矩形与合成样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowOccluder {
    pub rect: Rect,
    pub style: OccluderStyle,
}

/// 正在进行的地面窗后穿行状态（支持连穿相邻/重叠障碍窗，并在允许无出口钻入时保持窗后停驻）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WindowPassState {
    /// 本次连穿覆盖的连续障碍窗集合（按推进顺序，至少 1 个）。
    pub windows: Vec<SurfaceId>,
    /// 当前供 100ms 快通道跟踪的主遮挡窗（优先取正包裹猫脚底的窗口）。
    pub primary: SurfaceId,
    pub from_left: bool,
    /// 对侧完整落脚出口窗口 X；`None` 表示贴屏边无出口（允许钻入并窗后停驻）。
    pub exit_win_x: Option<i32>,
    pub style: OccluderStyle,
    /// 脚底最近一次复核是否已位于任一活跃障碍窗水平遮挡区间内。
    pub inside: bool,
}

/// 活跃窗后穿行的单拍复核结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ActivePassStatus {
    /// 需要从障碍检测中忽略的正在穿越窗口集合。
    pub ignore: Vec<SurfaceId>,
    /// 穿越该连片窗口所需的最小对侧落脚窗口 X。
    pub exit_win_x: Option<i32>,
    /// 是否正从左侧向右穿越。
    pub from_left: bool,
    /// 脚底此刻是否位于任一活跃障碍窗水平遮挡区间内。
    pub inside: bool,
}

/// 沿穿行方向将与现有连片外扩区间严格重叠（间距 `< 2 * BODY_HALF_W`）的新障碍窗并入集合。
fn grow_blocker_cluster(
    ids: &mut Vec<SurfaceId>,
    mut span: (i32, i32),
    from_left: bool,
    blockers: &[BlockingWindow],
    s: f32,
) -> (i32, i32) {
    let (anchor_l, anchor_r) = span;
    let mut changed = true;
    while changed {
        changed = false;
        for &b in blockers {
            if b.rect.w <= 0 || b.rect.h <= 0 || ids.contains(&b.id) {
                continue;
            }
            let (bl, br) = padded_blocker_x(b.rect, s);
            let touches = if from_left {
                bl >= anchor_l && bl < span.1
            } else {
                br <= anchor_r && br > span.0
            };
            if touches {
                ids.push(b.id);
                span.0 = span.0.min(bl);
                span.1 = span.1.max(br);
                changed = true;
            }
        }
    }
    span
}

/// 沿穿行方向合并外扩区间严格重叠（间距 `< 2 * BODY_HALF_W`）的相邻障碍窗。
fn expand_blocker_cluster(
    seed: BlockingWindow,
    from_left: bool,
    blockers: &[BlockingWindow],
    s: f32,
) -> (Vec<SurfaceId>, i32, i32) {
    let mut ids = vec![seed.id];
    let (span_l, span_r) = grow_blocker_cluster(
        &mut ids,
        padded_blocker_x(seed.rect, s),
        from_left,
        blockers,
        s,
    );
    (ids, span_l, span_r)
}

/// 窗后穿行规划失败原因（仅 `NoExitSpace` 需要向调试面板提示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PassPlanError {
    NotEligible,
    NoExitSpace,
}

/// 从当前仍遮挡猫身体的障碍窗中筛出本次穿行仍存活的窗口，并计算外包区间、主遮挡窗与全量障碍窗。
fn collect_live_pass_windows(
    windows: &[SurfaceId],
    cur_fx: i32,
    ctx: &Context,
) -> (
    Vec<SurfaceId>,
    i32,
    i32,
    Option<SurfaceId>,
    Vec<BlockingWindow>,
) {
    let s = safe_scale(ctx.scale);
    let blockers =
        crate::terrain::blocking_windows(&ctx.perception.windows, ctx.work, ctx.window, s);
    let (mut span_l, mut span_r) = (i32::MAX, i32::MIN);
    let mut live_windows = Vec::with_capacity(windows.len());
    let mut primary = None;
    for &id in windows {
        let Some(live) = blockers.iter().find(|b| b.id == id) else {
            continue;
        };
        let (pl, pr) = padded_blocker_x(live.rect, s);
        span_l = span_l.min(pl);
        span_r = span_r.max(pr);
        if primary.is_none() && cur_fx > pl && cur_fx < pr {
            primary = Some(id);
        }
        live_windows.push(id);
    }
    (live_windows, span_l, span_r, primary, blockers)
}

/// 为指定地面障碍窗规划窗后穿行；相邻/重叠障碍窗会自动并入连穿，无出口时按开关决定钻入或拒绝。
fn plan_window_pass_for_blocker(
    blocker: BlockingWindow,
    from_left: bool,
    style: OccluderStyle,
    blockers: &[BlockingWindow],
    ctx: &Context,
) -> Result<WindowPassState, PassPlanError> {
    if !ctx.window_terrain
        || ctx.do_not_disturb
        || ctx.support.is_some_and(|id| !id.is_work_floor())
        || blocker.rect.w <= 0
        || blocker.rect.h <= 0
    {
        return Err(PassPlanError::NotEligible);
    }
    let s = safe_scale(ctx.scale);
    let hw = half_win_w(&ctx.window);
    let (windows, span_l, span_r) = expand_blocker_cluster(blocker, from_left, blockers, s);
    let exit_fx = if from_left { span_r } else { span_l };
    let raw_exit = exit_fx.saturating_sub(hw);
    let (min_x, max_x, _) = grounded_bounds(ctx);
    let exit_win_x = if raw_exit >= min_x && raw_exit <= max_x {
        Some(raw_exit)
    } else if ctx.allow_pass_without_exit {
        None
    } else {
        return Err(PassPlanError::NoExitSpace);
    };
    Ok(WindowPassState {
        primary: blocker.id,
        windows,
        from_left,
        exit_win_x,
        style,
        inside: false,
    })
}

/// 将 `x` 沿穿行方向延伸，确保不短于对侧出口 `exit_win_x`。
pub(super) fn extend_x_for_pass(x: i32, exit_win_x: i32, from_left: bool) -> i32 {
    if from_left {
        x.max(exit_win_x)
    } else {
        x.min(exit_win_x)
    }
}

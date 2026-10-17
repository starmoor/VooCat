//! 遇高窗穿行实验模式：定义穿行/遮挡样式枚举与地面窗后穿行状态规划、跟踪和取消。

use crate::{
    geom::{Point, Rect},
    terrain::{BlockingWindow, SurfaceId, half_win_w, padded_blocker_x},
    time::MonoMs,
};

use super::{Behavior, BehaviorState, Context, WALK_SPEED, geom::grounded_bounds, safe_scale};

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

impl BehaviorState {
    /// 当前是否处于探头或窗后穿行/停驻遮挡态，若是则返回主 `(窗口, 遮挡样式)`。
    pub fn occluded_window(&self) -> Option<(SurfaceId, OccluderStyle)> {
        if let Some(id) = self.peek_window() {
            return Some((id, OccluderStyle::Hide));
        }
        if allows_sheltered_pass(self.current)
            && let Some(pass) = self.window_pass.as_ref()
            && (self.current == Behavior::Walk || pass.inside)
        {
            return Some((pass.primary, pass.style));
        }
        None
    }

    /// 返回当前生效的全部遮挡 `(窗口, 遮挡样式)`；非遮挡态返回空 `Vec`（无堆分配）。
    pub fn occluded_windows(&self) -> Vec<(SurfaceId, OccluderStyle)> {
        if let Some(id) = self.peek_window() {
            return vec![(id, OccluderStyle::Hide)];
        }
        if allows_sheltered_pass(self.current)
            && let Some(pass) = self.window_pass.as_ref()
            && (self.current == Behavior::Walk || pass.inside)
        {
            return pass.windows.iter().map(|&id| (id, pass.style)).collect();
        }
        Vec::new()
    }

    /// 当前需要快通道盯住的遮挡窗口句柄（探头或窗后穿行主窗）。
    pub fn occluded_window_id(&self) -> Option<u64> {
        self.occluded_window()
            .and_then(|(id, _)| SurfaceId::window_id(id))
    }

    /// 返回当前需要快通道盯住的全部遮挡窗口句柄（去重，主窗排在最前）。
    pub fn occluded_window_ids(&self) -> Vec<u64> {
        let mut out = Vec::new();
        if let Some(id) = self.occluded_window_id() {
            out.push(id);
        }
        for (surf, _) in self.occluded_windows() {
            if let Some(id) = SurfaceId::window_id(surf)
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        out
    }

    /// 若 `id` 属于当前生效的遮挡窗口（探头或连穿窗群），返回其 `pid`。
    pub fn occluded_window_pid(&self, id: u64) -> Option<u32> {
        if let Some(SurfaceId::WindowTop { id: wid, pid }) = self.peek_window() {
            return (wid == id).then_some(pid);
        }
        let pass = self.window_pass.as_ref()?;
        if !allows_sheltered_pass(self.current) || (self.current != Behavior::Walk && !pass.inside)
        {
            return None;
        }
        pass.windows.iter().find_map(|&surf| match surf {
            SurfaceId::WindowTop { id: wid, pid } if wid == id => Some(pid),
            _ => None,
        })
    }

    /// 取出并清空最近一次因对侧贴屏边而拒绝窗后穿行的提示文案。
    pub fn take_pass_reject(&mut self) -> Option<&'static str> {
        self.pass_reject.take()
    }

    /// 取出并清空最近一次行走被障碍窗挡住或超时中止的原因文案。
    pub fn take_walk_stop_reason(&mut self) -> Option<&'static str> {
        self.walk_stop_reason.take()
    }

    /// 供测试与 `sim-micro` 强制触发单个微动作；若当前主行为不在允许宿主列表内则返回明确错误，避免下一拍被 `sync_host` 静默清掉。
    pub fn force_micro(
        &mut self,
        id: super::MicroId,
        variant: Option<u8>,
    ) -> Result<(), &'static str> {
        if !id.spec().hosts.contains(self.current) {
            return Err("当前主行为不支持该微动作");
        }
        self.micros.force_start(id, variant);
        Ok(())
    }

    /// 调试面板切换穿行模式或无出口开关时实时同步：关掉无出口开关时立即解除死胡同/停驻遮挡。
    pub fn sync_window_pass_mode(&mut self, mode: WindowPassMode, allow_without_exit: bool) {
        if let Some(ref mut pass) = self.window_pass {
            let dead_end_or_sheltered = pass.exit_win_x.is_none() || self.current != Behavior::Walk;
            if let Some(style) = mode.behind_style()
                && (allow_without_exit || !dead_end_or_sheltered)
            {
                pass.style = style;
            } else {
                self.window_pass = None;
            }
        }
    }

    /// 原地取消探头与窗后穿行遮挡态，不瞬移窗口位置（用于关闭窗顶地形或调试改坐标）。
    pub fn cancel_occlusion_in_place(&mut self, now: MonoMs) {
        self.window_pass = None;
        self.cancel_peek_in_place(now);
    }

    /// 复核非行走态的窗后停驻遮挡：窗口被移开、抬高、关闭或关闭开关时立即释放（揪出小猫）。
    pub(crate) fn refresh_sheltered_window_pass(&mut self, ctx: &Context, keep_for_privacy: bool) {
        let Some(mut pass) = self.window_pass.take() else {
            return;
        };
        if !pass.inside
            || !allows_sheltered_pass(self.current)
            || !ctx.window_terrain
            || ctx.do_not_disturb
            || (!ctx.allow_pass_without_exit && !keep_for_privacy)
            || ctx.support.is_some_and(|id| !id.is_work_floor())
        {
            return;
        }
        let Some(style) = ctx.window_pass_mode.behind_style() else {
            return;
        };
        let cur_fx = ctx.window.x.saturating_add(half_win_w(&ctx.window));
        let (live_windows, _, _, primary, _) =
            collect_live_pass_windows(&pass.windows, cur_fx, ctx);
        let Some(primary) = primary else {
            return;
        };
        pass.primary = primary;
        pass.windows = live_windows;
        pass.style = style;
        pass.inside = true;
        self.window_pass = Some(pass);
    }

    /// 窗口快照或快通道跟踪更新时实时复核遮挡态：探头目标或穿行遮挡窗失效/落入背景墙后原地清掉阴影。
    pub(crate) fn refresh_window_occlusion(
        &mut self,
        ctx: &Context,
        keep_for_privacy: bool,
        now: MonoMs,
    ) {
        if let Some(id) = self.peek_window()
            && super::peek::find_live_window(ctx, id).is_none()
        {
            self.cancel_peek_in_place(now);
        }
        if self.window_pass.is_none() {
            return;
        }
        if self.current == Behavior::Walk {
            self.prune_active_window_pass(ctx);
        } else {
            self.refresh_sheltered_window_pass(ctx, keep_for_privacy);
        }
    }

    fn prune_active_window_pass(&mut self, ctx: &Context) {
        let Some(mut pass) = self.window_pass.take() else {
            return;
        };
        if !ctx.window_terrain
            || ctx.do_not_disturb
            || ctx.support.is_some_and(|id| !id.is_work_floor())
        {
            return;
        }
        let Some(style) = ctx.window_pass_mode.behind_style() else {
            return;
        };
        let cur_fx = ctx.window.x.saturating_add(half_win_w(&ctx.window));
        let (live_windows, span_l, span_r, primary, _) =
            collect_live_pass_windows(&pass.windows, cur_fx, ctx);
        if live_windows.is_empty() {
            return;
        }
        let inside = primary.is_some();
        let exited = (pass.from_left && cur_fx >= span_r) || (!pass.from_left && cur_fx <= span_l);
        if !inside && ((cur_fx > span_l && cur_fx < span_r) || exited) {
            return;
        }
        pass.primary = primary.unwrap_or(live_windows[0]);
        pass.windows = live_windows;
        pass.style = style;
        pass.inside = inside;
        self.window_pass = Some(pass);
    }

    /// 复核活跃窗后穿行状态：动态并入新贴靠障碍窗；窗口消失/被拖开留缝、抬高、模式切换、出界或走出对侧时原地清除。
    pub(super) fn update_active_window_pass(
        &mut self,
        ctx: &Context,
        target_win_x: i32,
    ) -> ActivePassStatus {
        let Some(mut pass) = self.window_pass.take() else {
            return ActivePassStatus::default();
        };
        if !ctx.window_terrain
            || ctx.do_not_disturb
            || ctx.support.is_some_and(|id| !id.is_work_floor())
        {
            return ActivePassStatus::default();
        }
        let Some(style) = ctx.window_pass_mode.behind_style() else {
            return ActivePassStatus::default();
        };
        let s = safe_scale(ctx.scale);
        let hw = half_win_w(&ctx.window);
        let cur_fx = ctx.window.x.saturating_add(hw);
        let (mut live_windows, span_l, span_r, primary, blockers) =
            collect_live_pass_windows(&pass.windows, cur_fx, ctx);
        if live_windows.is_empty() {
            return ActivePassStatus::default();
        }
        let inside = primary.is_some();
        if !inside && cur_fx > span_l && cur_fx < span_r {
            // 连穿窗口中途被拖开导致猫落入清晰空隙时释放穿行态，交由常规避障决策。
            return ActivePassStatus::default();
        }
        let target_fx = target_win_x.saturating_add(hw);
        if inside && target_fx != cur_fx {
            pass.from_left = target_fx > cur_fx;
        }
        let (span_l, span_r) = grow_blocker_cluster(
            &mut live_windows,
            (span_l, span_r),
            pass.from_left,
            &blockers,
            s,
        );
        let exit_fx = if pass.from_left { span_r } else { span_l };
        let raw_exit = exit_fx.saturating_sub(hw);
        let (min_x, max_x, _) = grounded_bounds(ctx);
        let exit_win_x = if raw_exit >= min_x && raw_exit <= max_x {
            Some(raw_exit)
        } else if ctx.allow_pass_without_exit {
            None
        } else {
            return ActivePassStatus::default();
        };
        let exited = if pass.from_left {
            cur_fx >= span_r
        } else {
            cur_fx <= span_l
        };
        if exited {
            return ActivePassStatus::default();
        }
        let reversed_before_entry = !inside
            && if pass.from_left {
                target_fx < span_l
            } else {
                target_fx > span_r
            };
        if reversed_before_entry {
            return ActivePassStatus::default();
        }
        let from_left = pass.from_left;
        pass.primary = primary.unwrap_or(live_windows[0]);
        pass.windows.clone_from(&live_windows);
        pass.style = style;
        pass.exit_win_x = exit_win_x;
        pass.inside = inside;
        self.window_pass = Some(pass);
        ActivePassStatus {
            ignore: live_windows,
            exit_win_x,
            from_left,
            inside,
        }
    }

    /// 尝试对不可跳障碍窗发起窗后穿行，成功时返回 `Some(对侧出口 X)`；无出口允许钻入时返回 `Some(None)`。
    pub(super) fn try_begin_window_pass(
        &mut self,
        blocker: BlockingWindow,
        from_left: bool,
        blockers: &[BlockingWindow],
        report_reject: bool,
        ctx: &Context,
    ) -> Option<Option<i32>> {
        let style = ctx.window_pass_mode.behind_style()?;
        match plan_window_pass_for_blocker(blocker, from_left, style, blockers, ctx) {
            Ok(plan) => {
                let exit = plan.exit_win_x;
                self.pass_reject = None;
                self.window_pass = Some(plan);
                Some(exit)
            }
            Err(PassPlanError::NoExitSpace) => {
                if report_reject {
                    self.pass_reject = Some(if from_left {
                        "右侧窗口已贴近屏幕边缘，窗后无落脚出口，已停在窗缘（可留出空隙、勾选「无出口允许钻入」或切「窗前过」）"
                    } else {
                        "左侧窗口已贴近屏幕边缘，窗后无落脚出口，已停在窗缘（可留出空隙、勾选「无出口允许钻入」或切「窗前过」）"
                    });
                }
                None
            }
            Err(PassPlanError::NotEligible) => None,
        }
    }

    /// 延长当前 `Walk` 的截止时刻，避免穿行延伸目标后在窗后中途超时中止。
    pub(super) fn extend_walk_deadline(&mut self, here: Point, to: Point, now: MonoMs, scale: f32) {
        let dx = (i64::from(to.x) - i64::from(here.x)).abs();
        let dy = (i64::from(to.y) - i64::from(here.y)).abs();
        let speed = f64::from(WALK_SPEED) * f64::from(scale.max(0.01));
        let need_ms = ((dx + dy) as f64 / speed * 1000.0).clamp(0.0, u64::MAX as f64) as u64;
        let want = MonoMs(now.0.saturating_add(need_ms).saturating_add(3000));
        if self.runner.active.deadline.is_some_and(|d| want > d) {
            self.runner.active.deadline = Some(want);
        }
    }
}

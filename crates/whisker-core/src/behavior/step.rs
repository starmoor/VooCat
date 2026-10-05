//! 行为状态机的状态进入、单拍推进与同伴查找。

use crate::{mind::FlavorReason, perceive::Presence};

use super::*;

const GROOM_CUE: SpeechCue = SpeechCue {
    reason: FlavorReason::Groom,
    chance: 0.12,
    cooldown_ms: 180_000,
};
const YAWN_CUE: SpeechCue = SpeechCue {
    reason: FlavorReason::Yawn,
    chance: 0.12,
    cooldown_ms: 180_000,
};

impl BehaviorState {
    pub(super) fn enter_idle(&mut self, now: MonoMs) {
        self.record_peek_exit_if_needed();
        self.peek_roll = None;
        if !self.window_pass.as_ref().is_some_and(|p| p.inside) {
            self.window_pass = None;
        }
        let preserve_wander = matches!(
            self.current,
            Behavior::Groom | Behavior::Yawn | Behavior::Stretch
        );
        let extra = self.next_rand() % IDLE_MAX_EXTRA_MS;
        let deadline = MonoMs(now.0.saturating_add(IDLE_MIN_MS + extra));
        self.runner.active = ActiveAction::idle(now, deadline);
        self.current = Behavior::Idle;
        self.pending_flavor = None;
        self.micros.sync_host(Behavior::Idle);
        if !preserve_wander {
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
        }
    }

    pub(super) fn enter_step(&mut self, mut step: PlanStep, now: MonoMs, ctx: &Context) {
        let next = step.behavior;
        if next == Behavior::Idle {
            self.enter_idle(now);
            return;
        }
        if next != Behavior::Peek {
            self.record_peek_exit_if_needed();
        }
        let preserve_pass = (self.current == Behavior::Walk
            && matches!(
                step.payload,
                ActionPayload::Walk {
                    purpose: WalkPurpose::Wander | WalkPurpose::Nest,
                    ..
                }
            ))
            || (pass::allows_sheltered_pass(next)
                && !matches!(
                    step.payload,
                    ActionPayload::Walk {
                        purpose: WalkPurpose::JumpApproach | WalkPurpose::PeekApproach,
                        ..
                    }
                )
                && self.window_pass.as_ref().is_some_and(|p| p.inside));
        if !preserve_pass {
            self.window_pass = None;
        }
        if !matches!(next, Behavior::Groom | Behavior::Yawn | Behavior::Stretch) {
            self.wander_idle_ms = 0;
        }
        self.runner.last_non_idle = Some((next, now));
        self.pending_flavor = None;

        let deadline = match next {
            Behavior::Sleep => {
                self.sleep_budget_ms = SLEEP_MAX_MS / 2 + self.next_rand() % (SLEEP_MAX_MS / 2);
                self.awake_ms = 0;
                // 仅在地面入睡时更新窝；站在窗顶原地补觉不覆写 `self.nest`（见 TERRAIN_AND_JUMP.md §5.4）。
                if ctx.support.is_none_or(|s| s.is_work_floor()) {
                    self.nest = Point::new(ctx.window.x, ctx.window.y);
                }
                self.awake_budget_ms =
                    AWAKE_BUDGET_MS / 2 + self.next_rand() % (AWAKE_BUDGET_MS / 2);
                self.interest = 0.0;
                self.near_cursor_ms = 0;
                Some(MonoMs(now.0.saturating_add(SLEEP_MIN_MS)))
            }
            Behavior::ChaseCursor | Behavior::ChasePeer => {
                Some(MonoMs(now.0.saturating_add(CHASE_PATIENCE_MS)))
            }
            Behavior::Pounce => {
                // 扑过了这一轮就结束，想再追得重新看上它。
                self.interest = 0.0;
                self.near_cursor_ms = 0;
                Some(MonoMs(now.0.saturating_add(POUNCE_MS)))
            }
            Behavior::Watch => Some(MonoMs(now.0.saturating_add(WATCH_MAX_MS))),
            Behavior::Type => {
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Type, now, TYPE_COOLDOWN_MS);
                Some(MonoMs(now.0.saturating_add(TYPE_MS)))
            }
            Behavior::Stretch => Some(MonoMs(now.0.saturating_add(STRETCH_MS))),
            Behavior::Greet => Some(MonoMs(now.0.saturating_add(PEER_GREET_MS))),
            Behavior::Nuzzle => Some(MonoMs(now.0.saturating_add(PEER_NUZZLE_MS))),
            Behavior::Groom => {
                if !matches!(step.payload, ActionPayload::Groom { .. }) {
                    step.payload = ActionPayload::Groom {
                        style: self.roll_groom_style(),
                    };
                }
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Groom, now, GROOM_COOLDOWN_MS);
                self.pending_flavor = Some((Behavior::Groom, GROOM_CUE));
                let dur = GROOM_MIN_MS + self.next_rand() % GROOM_MAX_EXTRA_MS;
                Some(MonoMs(now.0.saturating_add(dur)))
            }
            Behavior::Yawn => {
                self.runner
                    .cooldowns
                    .set_action_cooldown(Behavior::Yawn, now, YAWN_COOLDOWN_MS);
                self.pending_flavor = Some((Behavior::Yawn, YAWN_CUE));
                Some(MonoMs(now.0.saturating_add(YAWN_MS)))
            }
            Behavior::Held => {
                if !matches!(step.payload, ActionPayload::Held { .. }) {
                    step.payload = ActionPayload::Held { struggled: false };
                }
                None
            }
            Behavior::Drop => None,
            Behavior::Jump => {
                let ok = if let ActionPayload::Jump(ref mut j) = step.payload {
                    self.prepare_jump_state(j, ctx)
                } else {
                    false
                };
                if !ok {
                    if step.on_fail == StepFail::Abort {
                        self.runner.plan.clear();
                    }
                    self.enter_idle(now);
                    return;
                }
                None
            }
            Behavior::Peek => {
                let ok = if let ActionPayload::Peek(ref mut p) = step.payload {
                    self.prepare_peek_state(p, now, ctx)
                } else {
                    false
                };
                if !ok {
                    if step.on_fail == StepFail::Abort {
                        self.runner.plan.clear();
                    }
                    self.enter_idle(now);
                    return;
                }
                self.peek_roll = None;
                None
            }
            Behavior::Walk => {
                self.peek_roll = None;
                let here = Point::new(ctx.window.x, ctx.window.y);
                let to = match step.payload {
                    ActionPayload::Walk { target, .. } => target,
                    _ => here,
                };
                if to.x != here.x {
                    self.facing_left = to.x < here.x;
                }
                let dx = (i64::from(to.x) - i64::from(here.x)).abs();
                let dy = (i64::from(to.y) - i64::from(here.y)).abs();
                let dist = (dx + dy) as f64;
                let speed = f64::from(WALK_SPEED) * f64::from(safe_scale(ctx.scale));
                let ms = (dist / speed * 1000.0).clamp(0.0, u64::MAX as f64) as u64;
                Some(MonoMs(now.0.saturating_add(ms).saturating_add(3000)))
            }
            Behavior::Idle => unreachable!("handled above"),
        };

        self.runner.active = ActiveAction {
            behavior: next,
            started: Some(now),
            deadline,
            phase: 0.0,
            on_fail: step.on_fail,
            payload: step.payload,
        };
        self.current = next;
        self.micros.sync_host(next);
    }

    /// 推进双槽位微动作，并在 `scruff_struggle` 触发时标记 `Held::struggled`。
    pub(super) fn tick_micros(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        policy: AmbientPolicy,
    ) {
        let host = self.current;
        let host_elapsed = self.runner.active.elapsed_ms(now);
        let recent_pet = modulate::within_ms(self.last_pet_at, now, modulate::VARIETY_WINDOW_MS);
        let tick = self.micros.tick(
            &micro::MicroContext {
                host,
                host_elapsed_ms: host_elapsed,
                now,
                dt_ms: dt_clamped,
                policy,
                personality: &ctx.personality,
                needs: &ctx.needs,
                activity: ctx.perception.activity as f32,
                recent_pet_60s: recent_pet,
            },
            &mut self.runner.cooldowns,
        );
        if tick.triggered_expressive == Some(MicroId::ScruffStruggle)
            && let ActionPayload::Held { struggled } = &mut self.runner.active.payload
        {
            *struggled = true;
        }
        if let Some(cue) = tick
            .triggered_expressive
            .and_then(|id| id.spec().speech)
            .or_else(|| tick.triggered_detail.and_then(|id| id.spec().speech))
        {
            self.pending_flavor = Some((host, cue));
        }
    }

    /// `SpeechGate`：`Flavor` 发射闸门（无气泡、主人在场、非睡觉、非安静、过同类与全局冷却并命中概率）。
    pub fn try_flavor(
        &mut self,
        cue: SpeechCue,
        now: MonoMs,
        presence: Presence,
        quiet: bool,
    ) -> Option<FlavorReason> {
        if quiet
            || !matches!(presence, Presence::Active | Presence::Idle)
            || self.current == Behavior::Sleep
            || self.bubble.as_ref().is_some_and(|b| now <= b.until)
            || !self.runner.cooldowns.is_flavor_ready(cue.reason, now)
        {
            return None;
        }
        let chance = if cue.chance.is_finite() {
            cue.chance.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if chance <= 0.0 || self.next_unit_f64() >= f64::from(chance) {
            return None;
        }
        self.runner
            .cooldowns
            .mark_flavor_spoken(cue.reason, now, cue.cooldown_ms);
        Some(cue.reason)
    }

    /// 推进当前非 `Idle` 动作，返回 `(单拍输出, 本拍结果)`。
    pub(super) fn tick_active(
        &mut self,
        now: MonoMs,
        dt_clamped: u64,
        ctx: &Context,
        policy: AmbientPolicy,
        just_entered: bool,
    ) -> (TickOutput, StepOutcome) {
        let here = Point::new(ctx.window.x, ctx.window.y);
        let scale = safe_scale(ctx.scale);
        let dt = dt_clamped as f32 / 1000.0;
        let expired = self.runner.active.is_expired(now);
        let quiet = policy == AmbientPolicy::Quiet;
        let none = TickOutput::default();

        match self.current {
            Behavior::Idle => (none, StepOutcome::Continue),
            Behavior::Held => {
                self.runner.active.phase += dt;
                (none, StepOutcome::Continue)
            }
            Behavior::Drop => self.tick_drop(now, dt_clamped, ctx),
            Behavior::Jump => self.tick_jump(now, dt_clamped, ctx, just_entered),
            Behavior::Peek => self.tick_peek(now, dt_clamped, ctx, policy, just_entered),
            Behavior::Sleep => {
                if self.runner.active.elapsed_ms(now) >= self.sleep_budget_ms
                    || (expired && ctx.needs.fatigue < 8.0)
                {
                    self.runner
                        .cooldowns
                        .mark_action_completed(Behavior::Sleep, now);
                    self.runner.plan.clear();
                    let insert_yawn = (self.next_rand() % 100) < 30;
                    if insert_yawn {
                        let _ = self.runner.plan.push(PlanStep::new(
                            Behavior::Stretch,
                            ActionPayload::None,
                            StepFail::Abort,
                        ));
                        (
                            none,
                            StepOutcome::Transition(PlanStep::new(
                                Behavior::Yawn,
                                ActionPayload::None,
                                StepFail::Abort,
                            )),
                        )
                    } else {
                        (
                            none,
                            StepOutcome::Transition(PlanStep::new(
                                Behavior::Stretch,
                                ActionPayload::None,
                                StepFail::Abort,
                            )),
                        )
                    }
                } else {
                    (none, StepOutcome::Continue)
                }
            }
            Behavior::Stretch | Behavior::Pounce | Behavior::Groom | Behavior::Yawn => {
                let outcome = if expired {
                    self.runner
                        .cooldowns
                        .mark_action_completed(self.current, now);
                    StepOutcome::Done
                } else {
                    StepOutcome::Continue
                };
                (none, outcome)
            }
            Behavior::Type => {
                if expired {
                    self.runner
                        .cooldowns
                        .mark_action_completed(Behavior::Type, now);
                    (none, StepOutcome::Done)
                } else {
                    self.runner.active.phase += dt * 14.0;
                    (none, StepOutcome::Continue)
                }
            }
            Behavior::Watch => {
                if quiet || ctx.do_not_disturb || expired {
                    (none, StepOutcome::Done)
                } else if self.interest >= 1.0 && ctx.perception.input_available {
                    (
                        none,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::ChaseCursor,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (none, StepOutcome::Continue)
                }
            }
            Behavior::Walk => {
                let ActionPayload::Walk {
                    target: raw_to,
                    purpose,
                    ..
                } = self.runner.active.payload
                else {
                    return (none, StepOutcome::Failed);
                };
                if ctx.do_not_disturb
                    && ctx.dnd_span.is_none()
                    && ctx.support.is_none_or(|s| s.is_work_floor())
                {
                    return (none, StepOutcome::Done);
                }
                // 宽限期内支撑面缺失时原地冻结且保留原目标，避免误判 arrived 或朝丢失窗顶继续迈步。
                if super::geom::try_current_platform(ctx).is_none() {
                    return (none, StepOutcome::Continue);
                }
                let (min_x, max_x, ground_y) = grounded_bounds(ctx);
                let mut to = Point::new(raw_to.x.clamp(min_x, max_x), ground_y);
                let mut blocked_glance = None;
                let mut inside_pass = false;
                if purpose != WalkPurpose::JumpApproach {
                    let pass_status = self.update_active_window_pass(ctx, to.x);
                    inside_pass = pass_status.inside;
                    if let Some(exit_x) = pass_status.exit_win_x {
                        let ext = pass::extend_x_for_pass(to.x, exit_x, pass_status.from_left)
                            .clamp(min_x, max_x);
                        if ext != to.x {
                            to.x = ext;
                            if let ActionPayload::Walk { ref mut target, .. } =
                                self.runner.active.payload
                            {
                                target.x = ext;
                            }
                        }
                        self.extend_walk_deadline(here, to, now, scale);
                    }
                    match self.resolve_floor_walk_obstacle(
                        to.x,
                        purpose,
                        &pass_status.ignore,
                        now,
                        ctx,
                    ) {
                        obstacle::WalkObstacle::Clear => {}
                        obstacle::WalkObstacle::JumpStarted
                        | obstacle::WalkObstacle::PeekStarted => {
                            return (none, StepOutcome::Continue);
                        }
                        obstacle::WalkObstacle::PassStarted {
                            exit_win_x: Some(exit_win_x),
                            from_left,
                        } => {
                            let ext = pass::extend_x_for_pass(to.x, exit_win_x, from_left)
                                .clamp(min_x, max_x);
                            to.x = ext;
                            if let ActionPayload::Walk { ref mut target, .. } =
                                self.runner.active.payload
                            {
                                target.x = ext;
                            }
                            self.extend_walk_deadline(here, to, now, scale);
                        }
                        obstacle::WalkObstacle::PassStarted {
                            exit_win_x: None, ..
                        } => {}
                        obstacle::WalkObstacle::ApproachEdge { stop_win_x } => {
                            to.x = stop_win_x;
                        }
                        obstacle::WalkObstacle::StoppedAtEdge { stop_win_x, glance } => {
                            to.x = stop_win_x;
                            blocked_glance = Some(glance);
                        }
                    }
                }
                let to_nest = purpose == WalkPurpose::Nest;
                // 跳跃助跑、探头接近与窗后穿行要求精确停在落点/窗缘，避免提前结束或差出 1..6px。
                let thresh = if matches!(
                    purpose,
                    WalkPurpose::JumpApproach | WalkPurpose::PeekApproach
                ) || self.window_pass.is_some()
                {
                    0
                } else {
                    (6.0 * scale).round().max(1.0) as i64
                };
                let arrived = (i64::from(to.x) - i64::from(here.x)).abs() <= thresh
                    && (i64::from(to.y) - i64::from(here.y)).abs() <= thresh;
                if arrived && (!just_entered || blocked_glance.is_some()) {
                    if let Some(glance) = blocked_glance {
                        self.facing_left = glance.x < here.x.saturating_add(ctx.window.w / 2);
                        self.set_blocked_glance(glance, now);
                        if to_nest {
                            self.runner.plan.clear();
                            return (
                                none,
                                StepOutcome::Transition(PlanStep::new(
                                    Behavior::Sleep,
                                    ActionPayload::None,
                                    StepFail::Abort,
                                )),
                            );
                        }
                    }
                    return (none, StepOutcome::Done);
                }
                let walk_expired = self.runner.active.is_expired(now);
                if !just_entered
                    && walk_expired
                    && (!to_nest || self.runner.active.phase >= 180.0 * 9.0)
                {
                    return (none, StepOutcome::Failed);
                }
                // 纯竖直的一步没有左右可言，保持原来的朝向。
                if to.x != here.x {
                    self.facing_left = to.x < here.x;
                } else if let Some(glance) = blocked_glance {
                    self.facing_left = glance.x < here.x.saturating_add(ctx.window.w / 2);
                }
                let speed_mult = if inside_pass {
                    pass::PASS_SPEED_MULT
                } else {
                    1.0
                };
                self.runner.active.phase += dt * 9.0 * speed_mult;
                let (new, _) =
                    if let ActionPayload::Walk { ref mut rem, .. } = self.runner.active.payload {
                        step_toward_accum(here, to, WALK_SPEED * speed_mult * scale * dt, rem)
                    } else {
                        return (none, StepOutcome::Failed);
                    };
                (
                    TickOutput {
                        move_to: Some(new),
                        landed: None,
                    },
                    StepOutcome::Continue,
                )
            }
            Behavior::ChaseCursor => {
                if quiet || ctx.do_not_disturb || expired {
                    // 耐心用完或免打扰清零兴趣与停留，避免发呆一拍又追上去。
                    self.interest = 0.0;
                    self.near_cursor_ms = 0;
                    return (none, StepOutcome::Done);
                }
                let Some(cursor) = ctx.perception.cursor else {
                    return (none, StepOutcome::Continue);
                };
                let on_window_top = ctx.support.is_some_and(|s| !s.is_work_floor());
                let (min_x, max_x, ground_y) = grounded_bounds(ctx);
                let desired_x = cursor.x.saturating_sub((HEAD_CENTER.0 * scale) as i32);
                let bound_x = desired_x.clamp(min_x, max_x);
                let (clamped_x, chase_glance) = obstacle::clamp_floor_chase_x(here.x, bound_x, ctx);
                let target = Point::new(clamped_x, ground_y);
                if desired_x != here.x {
                    self.facing_left = desired_x < here.x;
                }
                self.runner.active.phase += dt * 18.0;
                let (new, _) = step_toward(here, target, CHASE_SPEED * scale * dt);
                let dist_to_cursor = (i64::from(desired_x) - i64::from(here.x)).abs() as f32;
                if dist_to_cursor <= POUNCE_RANGE * scale {
                    (
                        none,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Pounce,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    )
                } else if (on_window_top || chase_glance.is_some())
                    && desired_x != clamped_x
                    && new.x == clamped_x
                    && (i64::from(desired_x) - i64::from(new.x)).abs() as f32 > POUNCE_RANGE * scale
                {
                    // 窗顶或障碍窗贴边仍够不到光标时改为 `Watch`，清零兴趣与停留防止下一拍立刻重追。
                    if let Some(glance) = chase_glance {
                        self.set_blocked_glance(glance, now);
                    }
                    self.interest = 0.0;
                    self.near_cursor_ms = 0;
                    (
                        TickOutput {
                            move_to: (new != here).then_some(new),
                            landed: None,
                        },
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Watch,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (
                        TickOutput {
                            move_to: Some(new),
                            landed: None,
                        },
                        StepOutcome::Continue,
                    )
                }
            }
            Behavior::Greet => {
                let Some((peer_pos, peer_head)) = self.find_peer(ctx).map(|p| (p.pos, p.head))
                else {
                    return (none, StepOutcome::Failed);
                };
                self.update_peer_head(peer_head);
                self.facing_left = peer_head.x < ctx.window.center().x;
                if expired {
                    let Some(id) = self.runner.active.peer().map(|(id, _)| id.to_string()) else {
                        return (none, StepOutcome::Failed);
                    };
                    let next = if within_nuzzle_range(here, peer_pos, scale) {
                        Behavior::Nuzzle
                    } else {
                        Behavior::ChasePeer
                    };
                    (
                        none,
                        StepOutcome::Transition(PlanStep::new(
                            next,
                            ActionPayload::Peer {
                                id,
                                last_head: peer_head,
                            },
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (none, StepOutcome::Continue)
                }
            }
            Behavior::ChasePeer => {
                let Some((peer_pos, peer_head)) = (!expired && !ctx.do_not_disturb)
                    .then(|| self.find_peer(ctx).map(|p| (p.pos, p.head)))
                    .flatten()
                else {
                    self.runner
                        .cooldowns
                        .set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    return (none, StepOutcome::Done);
                };
                self.update_peer_head(peer_head);
                let offset = (PEER_STOP_OFFSET * scale).round() as i32;
                let side_x = if here.x <= peer_pos.x {
                    peer_pos.x.saturating_sub(offset)
                } else {
                    peer_pos.x.saturating_add(offset)
                };
                let (min_x, max_x, ground_y) = grounded_bounds(ctx);
                let (clamped_x, _) =
                    obstacle::clamp_floor_chase_x(here.x, side_x.clamp(min_x, max_x), ctx);
                let target = clamp_point(Point::new(clamped_x, ground_y), &ctx.work, &ctx.window);
                if target.x != here.x {
                    self.facing_left = target.x < here.x;
                }
                self.runner.active.phase += dt * 16.0;
                let (new, arrived) = step_toward(here, target, CHASE_SPEED * 0.85 * scale * dt);
                let out = TickOutput {
                    move_to: Some(new),
                    landed: None,
                };
                if within_nuzzle_range(new, peer_pos, scale) {
                    let Some(id) = self.runner.active.peer().map(|(id, _)| id.to_string()) else {
                        return (out, StepOutcome::Done);
                    };
                    let new_center_x = new.x.saturating_add(ctx.window.w / 2);
                    self.facing_left = peer_head.x < new_center_x;
                    return (
                        out,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Nuzzle,
                            ActionPayload::Peer {
                                id,
                                last_head: peer_head,
                            },
                            StepFail::Abort,
                        )),
                    );
                }
                if arrived {
                    self.runner
                        .cooldowns
                        .set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    return (out, StepOutcome::Done);
                }
                (out, StepOutcome::Continue)
            }
            Behavior::Nuzzle => {
                if let Some(peer_head) = self.find_peer(ctx).map(|p| p.head) {
                    self.update_peer_head(peer_head);
                    self.facing_left = peer_head.x < ctx.window.center().x;
                }
                if expired {
                    self.runner
                        .cooldowns
                        .set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    self.runner
                        .cooldowns
                        .mark_action_completed(Behavior::Nuzzle, now);
                    (none, StepOutcome::Done)
                } else {
                    (none, StepOutcome::Continue)
                }
            }
        }
    }

    fn update_peer_head(&mut self, head: Point) {
        if let ActionPayload::Peer { last_head, .. } = &mut self.runner.active.payload {
            *last_head = head;
        }
    }

    pub(super) fn find_peer<'a>(&self, ctx: &Context<'a>) -> Option<&'a PeerCat> {
        let (id, _) = self.runner.active.peer()?;
        ctx.peers.iter().find(|peer| peer.id == id)
    }
}

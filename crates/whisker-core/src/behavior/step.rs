//! 行为状态机的状态进入、单拍推进与同伴查找。

use super::*;

impl BehaviorState {
    pub(super) fn enter_idle(&mut self, now: MonoMs) {
        let extra = self.next_rand() % IDLE_MAX_EXTRA_MS;
        let deadline = MonoMs(now.0.saturating_add(IDLE_MIN_MS + extra));
        self.runner.active = ActiveAction::idle(now, deadline);
        self.current = Behavior::Idle;
        self.wander_idle_ms = 0;
        self.wander_target_ms = self.roll_wander_target();
    }

    pub(super) fn enter_step(&mut self, step: PlanStep, now: MonoMs, ctx: &Context) {
        let next = step.behavior;
        if next == Behavior::Idle {
            self.enter_idle(now);
            return;
        }
        self.wander_idle_ms = 0;
        self.runner.cooldowns.mark_action_started(next, now);
        self.runner.last_non_idle = Some((next, now));

        let deadline = match next {
            Behavior::Sleep => {
                self.sleep_budget_ms = SLEEP_MAX_MS / 2 + self.next_rand() % (SLEEP_MAX_MS / 2);
                self.awake_ms = 0;
                // 睡在哪，哪就是窝。换了屏之后窝被夹到这块屏上，下次回的还是这里。
                self.nest = Point::new(ctx.window.x, ctx.window.y);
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
            Behavior::Walk => {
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
    }

    /// 推进当前非 `Idle` 动作，返回 `(新窗口位置, 本拍结果)`。
    pub(super) fn tick_active(
        &mut self,
        now: MonoMs,
        dt: f32,
        ctx: &Context,
        policy: AmbientPolicy,
        just_entered: bool,
    ) -> (Option<Point>, StepOutcome) {
        let here = Point::new(ctx.window.x, ctx.window.y);
        let scale = safe_scale(ctx.scale);
        let expired = self.runner.active.is_expired(now);
        let quiet = policy == AmbientPolicy::Quiet;

        match self.current {
            Behavior::Idle => (None, StepOutcome::Continue),
            Behavior::Sleep => {
                if self.runner.active.elapsed_ms(now) >= self.sleep_budget_ms
                    || (expired && ctx.needs.fatigue < 8.0)
                {
                    (
                        None,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Stretch,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (None, StepOutcome::Continue)
                }
            }
            Behavior::Stretch | Behavior::Pounce => {
                let outcome = if expired {
                    StepOutcome::Done
                } else {
                    StepOutcome::Continue
                };
                (None, outcome)
            }
            Behavior::Type => {
                if expired {
                    (None, StepOutcome::Done)
                } else {
                    self.runner.active.phase += dt * 14.0;
                    (None, StepOutcome::Continue)
                }
            }
            Behavior::Watch => {
                if quiet || expired {
                    (None, StepOutcome::Done)
                } else if self.interest >= 1.0 && ctx.perception.input_available {
                    (
                        None,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::ChaseCursor,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (None, StepOutcome::Continue)
                }
            }
            Behavior::Walk => {
                let Some(to) = self.runner.active.walk_target() else {
                    return (None, StepOutcome::Failed);
                };
                let to_nest = self.runner.active.is_walking_to_nest();
                let thresh = (6.0 * scale).round().max(1.0) as i64;
                let arrived = (i64::from(to.x) - i64::from(here.x)).abs() <= thresh
                    && (i64::from(to.y) - i64::from(here.y)).abs() <= thresh;
                if !just_entered {
                    if arrived {
                        return (None, StepOutcome::Done);
                    }
                    if expired && !to_nest {
                        return (None, StepOutcome::Failed);
                    }
                }
                // 纯竖直的一步没有左右可言，保持原来的朝向。
                if to.x != here.x {
                    self.facing_left = to.x < here.x;
                }
                self.runner.active.phase += dt * 9.0;
                let (new, _) = step_toward(here, to, WALK_SPEED * scale * dt);
                (Some(new), StepOutcome::Continue)
            }
            Behavior::ChaseCursor => {
                if quiet || expired {
                    // 耐心用完清零兴趣与停留，避免发呆一拍又追上去。
                    self.interest = 0.0;
                    self.near_cursor_ms = 0;
                    return (None, StepOutcome::Done);
                }
                let Some(cursor) = ctx.perception.cursor else {
                    return (None, StepOutcome::Continue);
                };
                let target = Point::new(
                    cursor.x.saturating_sub((HEAD_CENTER.0 * scale) as i32),
                    floor_y(&ctx.work, &ctx.window),
                );
                if target.x != here.x {
                    self.facing_left = target.x < here.x;
                }
                self.runner.active.phase += dt * 18.0;
                let (new, _) = step_toward(here, target, CHASE_SPEED * scale * dt);
                if (i64::from(target.x) - i64::from(here.x)).abs() as f32 <= POUNCE_RANGE * scale {
                    (
                        None,
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Pounce,
                            ActionPayload::None,
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (Some(new), StepOutcome::Continue)
                }
            }
            Behavior::Greet => {
                let Some(peer) = self.find_peer(ctx).cloned() else {
                    return (None, StepOutcome::Failed);
                };
                self.update_peer_head(peer.head);
                self.facing_left = peer.head.x < ctx.window.center().x;
                if expired {
                    let next = if within_nuzzle_range(here, &peer, scale) {
                        Behavior::Nuzzle
                    } else {
                        Behavior::ChasePeer
                    };
                    (
                        None,
                        StepOutcome::Transition(PlanStep::new(
                            next,
                            ActionPayload::Peer {
                                id: peer.id,
                                last_head: peer.head,
                            },
                            StepFail::Abort,
                        )),
                    )
                } else {
                    (None, StepOutcome::Continue)
                }
            }
            Behavior::ChasePeer => {
                let Some(peer) = (!expired).then(|| self.find_peer(ctx).cloned()).flatten() else {
                    self.runner
                        .cooldowns
                        .set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    return (None, StepOutcome::Done);
                };
                self.update_peer_head(peer.head);
                let offset = (PEER_STOP_OFFSET * scale).round() as i32;
                let side_x = if here.x <= peer.pos.x {
                    peer.pos.x.saturating_sub(offset)
                } else {
                    peer.pos.x.saturating_add(offset)
                };
                let target = clamp_point(
                    Point::new(side_x, floor_y(&ctx.work, &ctx.window)),
                    &ctx.work,
                    &ctx.window,
                );
                if target.x != here.x {
                    self.facing_left = target.x < here.x;
                }
                self.runner.active.phase += dt * 16.0;
                let (new, arrived) = step_toward(here, target, CHASE_SPEED * 0.85 * scale * dt);
                if within_nuzzle_range(new, &peer, scale) {
                    let new_center_x = new.x.saturating_add(ctx.window.w / 2);
                    self.facing_left = peer.head.x < new_center_x;
                    return (
                        Some(new),
                        StepOutcome::Transition(PlanStep::new(
                            Behavior::Nuzzle,
                            ActionPayload::Peer {
                                id: peer.id,
                                last_head: peer.head,
                            },
                            StepFail::Abort,
                        )),
                    );
                }
                if arrived {
                    self.runner
                        .cooldowns
                        .set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    return (Some(new), StepOutcome::Done);
                }
                (Some(new), StepOutcome::Continue)
            }
            Behavior::Nuzzle => {
                if let Some(peer) = self.find_peer(ctx).cloned() {
                    self.update_peer_head(peer.head);
                    self.facing_left = peer.head.x < ctx.window.center().x;
                }
                if expired {
                    self.runner
                        .cooldowns
                        .set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    (None, StepOutcome::Done)
                } else {
                    (None, StepOutcome::Continue)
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

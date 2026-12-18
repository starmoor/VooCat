//! 行为状态机的活跃动作单拍推进与同伴猫查找。
//! 子模块导航：`Walk` 单拍避障与步进推进 `walk`。

mod walk;

use super::*;

impl BehaviorState {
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
            Behavior::Pounce => self.tick_pounce(now, dt_clamped, ctx, expired),
            Behavior::Stretch | Behavior::Groom | Behavior::Yawn => {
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
            Behavior::Knead => {
                if expired {
                    self.runner
                        .cooldowns
                        .mark_action_completed(Behavior::Knead, now);
                    (none, StepOutcome::Done)
                } else {
                    // 柔和慢节奏交替踩奶（约 1.85s 一个完整左右周期）。
                    self.runner.active.phase += dt * 3.4;
                    (none, StepOutcome::Continue)
                }
            }
            Behavior::Watch => {
                if quiet || ctx.do_not_disturb || self.wants_sleep || expired {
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
            Behavior::Walk => self.tick_walk(now, dt, here, scale, ctx, just_entered),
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
                let dy_to_cursor =
                    (i64::from(cursor.y) - i64::from(head_y(ctx, HEAD_CENTER))).abs() as f32;
                const POUNCE_RANGE_Y: f32 = 120.0;
                if dist_to_cursor <= POUNCE_RANGE * scale && dy_to_cursor <= POUNCE_RANGE_Y * scale
                {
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
                let pid = self.runner.active.peer().map(|(id, _)| id);
                let asleep =
                    pid.is_some_and(|id| ctx.peers.iter().any(|p| p.id == id && p.sleeping));
                if asleep || expired {
                    let cd = &mut self.runner.cooldowns;
                    cd.set_peer_cooldown(now, PEER_COOLDOWN_MS);
                    if !asleep {
                        cd.mark_action_completed(Behavior::Nuzzle, now);
                    }
                    return (none, StepOutcome::Done);
                }
                (none, StepOutcome::Continue)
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
        ctx.peers
            .iter()
            .find(|peer| peer.id == id && !peer.sleeping)
    }
}

//! 同伴社交互动单拍推进：处理 `Greet`、`ChasePeer`、`Nuzzle` 状态转移与同伴查找。

use super::super::*;

impl BehaviorState {
    pub(super) fn tick_greet(
        &mut self,
        here: Point,
        scale: f32,
        ctx: &Context,
        expired: bool,
    ) -> (TickOutput, StepOutcome) {
        let none = TickOutput::default();
        let Some((peer_pos, peer_head)) = self.find_peer(ctx).map(|p| (p.pos, p.head)) else {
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

    pub(super) fn tick_chase_peer(
        &mut self,
        now: MonoMs,
        dt: f32,
        here: Point,
        scale: f32,
        ctx: &Context,
        expired: bool,
    ) -> (TickOutput, StepOutcome) {
        let none = TickOutput::default();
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
        let (clamped_x, _) = obstacle::clamp_floor_chase_x(here.x, side_x.clamp(min_x, max_x), ctx);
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

    pub(super) fn tick_nuzzle(
        &mut self,
        now: MonoMs,
        ctx: &Context,
        expired: bool,
    ) -> (TickOutput, StepOutcome) {
        let none = TickOutput::default();
        if let Some(peer_head) = self.find_peer(ctx).map(|p| p.head) {
            self.update_peer_head(peer_head);
            self.facing_left = peer_head.x < ctx.window.center().x;
        }
        let pid = self.runner.active.peer().map(|(id, _)| id);
        let asleep = pid.is_some_and(|id| ctx.peers.iter().any(|p| p.id == id && p.sleeping));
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

    fn update_peer_head(&mut self, head: Point) {
        if let ActionPayload::Peer { last_head, .. } = &mut self.runner.active.payload {
            *last_head = head;
        }
    }

    pub(in super::super) fn find_peer<'a>(&self, ctx: &Context<'a>) -> Option<&'a PeerCat> {
        let (id, _) = self.runner.active.peer()?;
        ctx.peers
            .iter()
            .find(|peer| peer.id == id && !peer.sleeping)
    }
}

//! 同伴动作传染状态机：同屏 600 逻辑 px 内同伴打哈欠或伸懒腰时，在 2–5 秒窗内触发同款动作，并带冷却防无限乒乓连锁。

use crate::{event::PeerAction, geom::safe_scale, time::MonoMs};

use super::{
    Behavior, BehaviorState, Context,
    modulate::within_ms,
    spec::AmbientPolicy,
    state::{ActionPayload, PlanStep, StepFail},
};

/// 传染感知半径（逻辑像素）。
pub(super) const CONTAGION_RANGE: f32 = 600.0;
/// 响应延迟窗（毫秒）：看到同伴动作后 2–5 秒内决定是否跟着做。
pub(super) const CONTAGION_WINDOW_MIN_MS: u64 = 2_000;
pub(super) const CONTAGION_WINDOW_MAX_MS: u64 = 5_000;
/// 同伴动作信号最大保鲜时长（毫秒），过期自动丢弃。
const PEER_SIGNAL_TTL_MS: u64 = 8_000;
/// 单次传染后的冷却期（毫秒），防止多猫间无限乒乓连锁。
pub(super) const CONTAGION_COOLDOWN_MS: u64 = 90_000;
/// 追踪的同伴动作条目上限，避免异常输入导致无界增长。
const MAX_TRACKED_PEERS: usize = 32;

#[derive(Debug, Clone)]
struct PeerSignal {
    id: String,
    action: PeerAction,
    at: MonoMs,
}

#[derive(Debug, Clone, Copy)]
struct PendingContagion {
    action: PeerAction,
    fire_at: MonoMs,
    expires_at: MonoMs,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ContagionState {
    signals: Vec<PeerSignal>,
    pending: Option<PendingContagion>,
    last_triggered_at: Option<MonoMs>,
}

impl ContagionState {
    pub(super) fn clear_pending(&mut self) {
        self.pending = None;
    }

    pub(super) fn prune_expired(&mut self, now: MonoMs) {
        self.signals
            .retain(|s| now.0.saturating_sub(s.at.0) <= PEER_SIGNAL_TTL_MS);
        if let Some(p) = self.pending
            && now > p.expires_at
        {
            self.pending = None;
        }
    }

    pub(super) fn in_cooldown(&self, now: MonoMs) -> bool {
        within_ms(self.last_triggered_at, now, CONTAGION_COOLDOWN_MS)
    }

    fn record_peer(&mut self, id: &str, action: PeerAction, now: MonoMs) {
        self.prune_expired(now);
        if id.is_empty() || self.in_cooldown(now) {
            return;
        }
        self.signals.retain(|s| s.id != id);
        if self.signals.len() >= MAX_TRACKED_PEERS {
            self.signals.remove(0);
        }
        self.signals.push(PeerSignal {
            id: id.to_string(),
            action,
            at: now,
        });
    }
}

fn is_suppressed(state: &BehaviorState, ctx: &Context, policy: AmbientPolicy) -> bool {
    policy == AmbientPolicy::Quiet
        || ctx.do_not_disturb
        || ctx.perception.password_focus
        || state.current == Behavior::Sleep
        || state.is_physical()
        || state.dizzy.is_active()
}

fn peer_in_range(peer_id: &str, ctx: &Context) -> bool {
    let max_dist = CONTAGION_RANGE * safe_scale(ctx.scale);
    let me = ctx.window.center();
    ctx.peers.iter().any(|peer| {
        !peer.sleeping
            && peer.id == peer_id
            && (ctx.work.contains(peer.head) || ctx.work.contains(peer.pos))
            && {
                let dx = peer.head.x as f32 - me.x as f32;
                let dy = peer.head.y as f32 - me.y as f32;
                let dist = dx.hypot(dy);
                dist.is_finite() && dist <= max_dist
            }
    })
}

impl BehaviorState {
    /// 记录一只同伴猫刚发起的打哈欠或伸懒腰事件；冷却期内直接忽略。
    pub fn note_peer_action(&mut self, peer_id: &str, action: PeerAction, now: MonoMs) {
        self.contagion.record_peer(peer_id, action, now);
    }

    /// 步进同伴传染状态机：在空闲、非抑制态下按 2–5 秒延迟窗触发同款动作并进入冷却。
    pub(super) fn tick_contagion(&mut self, now: MonoMs, ctx: &Context, policy: AmbientPolicy) {
        self.contagion.prune_expired(now);
        if is_suppressed(self, ctx, policy) {
            self.contagion.clear_pending();
            return;
        }
        if self.contagion.in_cooldown(now) {
            self.contagion.clear_pending();
            return;
        }
        if self.contagion.pending.is_none() {
            let candidate = self
                .contagion
                .signals
                .iter()
                .find(|sig| peer_in_range(&sig.id, ctx))
                .map(|sig| (sig.action, sig.at));
            if let Some((action, at)) = candidate {
                let span = CONTAGION_WINDOW_MAX_MS - CONTAGION_WINDOW_MIN_MS;
                let delay = CONTAGION_WINDOW_MIN_MS + (self.next_rand() % (span + 1));
                let fire_at = MonoMs(at.0.saturating_add(delay));
                let expires_at = MonoMs(fire_at.0.saturating_add(CONTAGION_WINDOW_MAX_MS));
                self.contagion.pending = Some(PendingContagion {
                    action,
                    fire_at,
                    expires_at,
                });
            }
        }
        let Some(pending) = self.contagion.pending else {
            return;
        };
        if now < pending.fire_at || self.current != Behavior::Idle {
            return;
        }
        let target_behavior = pending.action.behavior();
        if !self.runner.cooldowns.is_action_ready(target_behavior, now) {
            return;
        }
        self.contagion.pending = None;
        self.contagion.signals.clear();
        self.contagion.last_triggered_at = Some(now);
        self.enter_step(
            PlanStep::new(target_behavior, ActionPayload::None, StepFail::Abort),
            now,
            ctx,
        );
    }

    #[cfg(test)]
    pub fn contagion_pending(&self) -> Option<(PeerAction, MonoMs)> {
        self.contagion.pending.map(|p| (p.action, p.fire_at))
    }

    #[cfg(test)]
    pub fn contagion_in_cooldown(&self, now: MonoMs) -> bool {
        self.contagion.in_cooldown(now)
    }
}

#[cfg(test)]
#[path = "contagion_tests.rs"]
mod tests;

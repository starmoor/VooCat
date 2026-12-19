//! 同伴动作传染与近距离多猫社交互动状态机：
//! - 600 逻辑 px 内同伴打哈欠或伸懒腰时，在 2–5 秒窗内触发同款动作（90 秒独立冷却防乒乓连锁）；
//! - 260 逻辑 px 内近距离同伴触发凑近轻嗅（`Sniff`）、轻快追逐嬉戏（`PlayChase`）或贴贴伴睡（`CuddleNap`），带 120 秒独立社交冷却与全屏/隐私/免打扰静默门控。

use crate::{event::PeerAction, geom::safe_scale, time::MonoMs};

use super::{
    Behavior, BehaviorState, Context,
    modulate::within_ms,
    spec::AmbientPolicy,
    state::{ActionPayload, PlanStep, StepFail},
};

/// 传染感知半径（逻辑像素）。
pub(super) const CONTAGION_RANGE: f32 = 600.0;
/// 近距离多猫社交互动感知半径（逻辑像素）。
pub const SOCIAL_RANGE_PX: f32 = 260.0;
/// 响应延迟窗（毫秒）：看到同伴动作后 2–5 秒内决定是否跟着做。
pub(super) const CONTAGION_WINDOW_MIN_MS: u64 = 2_000;
pub(super) const CONTAGION_WINDOW_MAX_MS: u64 = 5_000;
/// 近距离社交响应延迟窗（毫秒）：比传染稍快，更自然贴近即时回应。
pub const SOCIAL_WINDOW_MIN_MS: u64 = 800;
pub const SOCIAL_WINDOW_MAX_MS: u64 = 2_200;
/// 同伴动作信号最大保鲜时长（毫秒），过期自动丢弃。
const PEER_SIGNAL_TTL_MS: u64 = 8_000;
/// 单次传染后的冷却期（毫秒），防止多猫间无限乒乓连锁。
pub(super) const CONTAGION_COOLDOWN_MS: u64 = 90_000;
/// 单次近距离社交互动后的独立冷却期（毫秒），防止多猫持续缠斗刷动作。
pub const SOCIAL_COOLDOWN_MS: u64 = 120_000;
/// 追踪的同伴动作条目上限，避免异常输入导致无界增长。
const MAX_TRACKED_PEERS: usize = 32;

#[derive(Debug, Clone)]
struct PeerSignal {
    id: String,
    action: PeerAction,
    at: MonoMs,
}

#[derive(Debug, Clone)]
struct PendingContagion {
    peer_id: String,
    action: PeerAction,
    fire_at: MonoMs,
    expires_at: MonoMs,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ContagionState {
    signals: Vec<PeerSignal>,
    pending: Option<PendingContagion>,
    last_triggered_at: Option<MonoMs>,
    last_social_at: Option<MonoMs>,
}

impl ContagionState {
    pub(super) fn clear_pending(&mut self) {
        self.pending = None;
    }

    pub(super) fn prune_expired(&mut self, now: MonoMs) {
        self.signals
            .retain(|s| now.0.saturating_sub(s.at.0) <= PEER_SIGNAL_TTL_MS);
        if let Some(p) = &self.pending
            && now > p.expires_at
        {
            self.pending = None;
        }
    }

    pub(super) fn in_cooldown(&self, now: MonoMs) -> bool {
        within_ms(self.last_triggered_at, now, CONTAGION_COOLDOWN_MS)
    }

    pub(super) fn in_social_cooldown(&self, now: MonoMs) -> bool {
        within_ms(self.last_social_at, now, SOCIAL_COOLDOWN_MS)
    }

    fn action_in_cooldown(&self, action: PeerAction, now: MonoMs) -> bool {
        if action.is_close_social() {
            self.in_social_cooldown(now)
        } else {
            self.in_cooldown(now)
        }
    }

    fn record_peer(&mut self, id: &str, action: PeerAction, now: MonoMs) {
        self.prune_expired(now);
        if id.is_empty() || self.action_in_cooldown(action, now) {
            return;
        }
        self.signals
            .retain(|s| !(s.id == id && s.action.is_close_social() == action.is_close_social()));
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

fn peer_in_range(peer_id: &str, action: PeerAction, ctx: &Context) -> bool {
    let base_range = if action.is_close_social() {
        SOCIAL_RANGE_PX
    } else {
        CONTAGION_RANGE
    };
    let max_dist = base_range * safe_scale(ctx.scale);
    let me = ctx.window.center();
    let allow_sleeping_peer = action == PeerAction::CuddleNap;
    ctx.peers.iter().any(|peer| {
        (allow_sleeping_peer || !peer.sleeping)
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
    /// 记录一只同伴猫刚发起的传染或近距离社交事件；对应通道冷却期内直接忽略。
    pub fn note_peer_action(&mut self, peer_id: &str, action: PeerAction, now: MonoMs) {
        self.contagion.record_peer(peer_id, action, now);
    }

    /// 步进同伴传染与近距离社交互动状态机：在空闲、非抑制态下按延迟窗触发对应动作并进入独立冷却。
    pub(super) fn tick_contagion(&mut self, now: MonoMs, ctx: &Context, policy: AmbientPolicy) {
        self.contagion.prune_expired(now);
        if is_suppressed(self, ctx, policy) {
            self.contagion.clear_pending();
            return;
        }
        if let Some(pending) = &self.contagion.pending
            && self.contagion.action_in_cooldown(pending.action, now)
        {
            self.contagion.clear_pending();
        }
        if self.contagion.pending.is_none() {
            let candidate = self
                .contagion
                .signals
                .iter()
                .find(|sig| {
                    !self.contagion.action_in_cooldown(sig.action, now)
                        && peer_in_range(&sig.id, sig.action, ctx)
                })
                .map(|sig| (sig.id.clone(), sig.action, sig.at));
            if let Some((peer_id, action, at)) = candidate {
                let (min_ms, max_ms) = if action.is_close_social() {
                    (SOCIAL_WINDOW_MIN_MS, SOCIAL_WINDOW_MAX_MS)
                } else {
                    (CONTAGION_WINDOW_MIN_MS, CONTAGION_WINDOW_MAX_MS)
                };
                let span = max_ms - min_ms;
                let delay = min_ms + (self.next_rand() % (span + 1));
                let fire_at = MonoMs(at.0.saturating_add(delay));
                let expires_at = MonoMs(fire_at.0.saturating_add(PEER_SIGNAL_TTL_MS));
                self.contagion.pending = Some(PendingContagion {
                    peer_id,
                    action,
                    fire_at,
                    expires_at,
                });
            }
        }
        let Some(pending) = self.contagion.pending.as_ref() else {
            return;
        };
        let target_behavior = pending.action.behavior();
        let ready_state = self.current == Behavior::Idle
            || (pending.action.is_close_social()
                && matches!(self.current, Behavior::Greet | Behavior::Watch));
        if now < pending.fire_at {
            return;
        }
        if pending.action.is_close_social() && self.current == target_behavior {
            self.contagion.pending = None;
            self.contagion
                .signals
                .retain(|s| !s.action.is_close_social());
            self.contagion.last_social_at = Some(now);
            return;
        }
        if !ready_state {
            return;
        }
        if !pending.action.is_close_social()
            && !self.runner.cooldowns.is_action_ready(target_behavior, now)
        {
            return;
        }
        let Some(pending) = self.contagion.pending.take() else {
            return;
        };
        let payload = match pending.action {
            PeerAction::Sniff | PeerAction::PlayChase => ctx
                .peers
                .iter()
                .find(|p| p.id == pending.peer_id && !p.sleeping)
                .map(|p| ActionPayload::Peer {
                    id: pending.peer_id.clone(),
                    last_head: p.head,
                })
                .unwrap_or(ActionPayload::None),
            PeerAction::Yawn | PeerAction::Stretch | PeerAction::CuddleNap => ActionPayload::None,
        };
        if pending.action.is_close_social() {
            self.contagion
                .signals
                .retain(|s| !s.action.is_close_social());
            self.contagion.last_social_at = Some(now);
        } else {
            self.contagion
                .signals
                .retain(|s| s.action.is_close_social());
            self.contagion.last_triggered_at = Some(now);
        }
        self.enter_step(
            PlanStep::new(target_behavior, payload, StepFail::Abort),
            now,
            ctx,
        );
    }

    #[cfg(test)]
    pub fn contagion_pending(&self) -> Option<(PeerAction, MonoMs)> {
        self.contagion
            .pending
            .as_ref()
            .map(|p| (p.action, p.fire_at))
    }

    #[cfg(test)]
    pub fn contagion_in_cooldown(&self, now: MonoMs) -> bool {
        self.contagion.in_cooldown(now)
    }

    #[cfg(test)]
    pub fn social_in_cooldown(&self, now: MonoMs) -> bool {
        self.contagion.in_social_cooldown(now)
    }
}

#[cfg(test)]
#[path = "contagion_tests.rs"]
mod tests;

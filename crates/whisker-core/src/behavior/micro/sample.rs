//! 双槽位过程微动作的竞争泊松采样、槽位推进与性格/情绪速率调制。

use super::{ActiveMicro, BlendMode, MICRO_COUNT, MicroContext, MicroGroup, MicroId, MicroRunner};
use crate::behavior::{
    Behavior, modulate,
    spec::{AmbientPolicy, ChannelMask},
    state::CooldownBook,
};

impl MicroRunner {
    pub(super) fn try_spawn(
        &mut self,
        group: MicroGroup,
        other_channels: ChannelMask,
        dt_sec: f64,
        ctx: &MicroContext<'_>,
        cooldowns: &CooldownBook,
    ) -> Option<MicroId> {
        let quiet = ctx.policy == AmbientPolicy::Quiet;
        let host_busy = ctx.host.spec().busy_channels;
        let mut candidates = [(MicroId::EarTwitch, 0.0f32); MICRO_COUNT];
        let mut count = 0usize;
        for id in MicroId::ALL {
            let spec = id.spec();
            if spec.group != group
                || !spec.hosts.contains(ctx.host)
                || ctx.host_elapsed_ms < spec.min_host_elapsed_ms
                || (quiet && !spec.allow_in_quiet)
                || !cooldowns.is_micro_ready(id, ctx.now)
                || spec.channels.intersects(other_channels)
                || (spec.blend == BlendMode::Override && spec.channels.intersects(host_busy))
            {
                continue;
            }
            let mut factor = modulated_factor(id, ctx);
            if id == MicroId::HeldCurl {
                factor *= self.held_weight_mod.curl_mult;
            } else if id == MicroId::ScruffStruggle {
                factor *= self.held_weight_mod.struggle_mult;
                if self.drag_shake > 0.0 {
                    factor = (factor * (1.0 + 1.8 * self.drag_shake)).min(3.0);
                }
            }
            let rate = spec.base_rate_per_sec * factor;
            if rate.is_finite() && rate > 0.0 {
                candidates[count] = (id, rate);
                count += 1;
            }
        }
        self.sample_candidates(&candidates[..count], dt_sec)
    }

    /// 竞争泊松叠加精确抽样：`P_fire = -expm1(-Lambda * dt_sec)`，非有限或非正速率自动归零。
    pub(in crate::behavior) fn sample_candidates(
        &mut self,
        candidates: &[(MicroId, f32)],
        dt_sec: f64,
    ) -> Option<MicroId> {
        if !dt_sec.is_finite() || dt_sec <= 0.0 || candidates.is_empty() {
            return None;
        }
        let mut lambda_sum = 0.0f64;
        let mut last_valid = None;
        for &(id, rate) in candidates {
            if rate.is_finite() && rate > 0.0 {
                lambda_sum += f64::from(rate);
                last_valid = Some(id);
            }
        }
        let fallback = last_valid?;
        if !lambda_sum.is_finite() || lambda_sum <= 0.0 {
            return None;
        }
        let p_fire = -(-lambda_sum * dt_sec).exp_m1();
        if self.next_unit_f64() >= p_fire {
            return None;
        }
        let target = self.next_unit_f64() * lambda_sum;
        let mut acc = 0.0f64;
        for &(id, rate) in candidates {
            if rate.is_finite() && rate > 0.0 {
                acc += f64::from(rate);
                if target < acc {
                    return Some(id);
                }
            }
        }
        Some(fallback)
    }
}

pub(super) fn advance_slot(slot: &mut Option<ActiveMicro>, dt_ms: u64) {
    if let Some(active) = slot {
        active.elapsed_ms = active.elapsed_ms.saturating_add(dt_ms);
        if active.is_finished() {
            *slot = None;
        }
    }
}

fn modulated_factor(id: MicroId, ctx: &MicroContext<'_>) -> f32 {
    let lively = ctx.personality.effective_lively(ctx.needs, ctx.age_months);
    let base = match id {
        MicroId::ScruffStruggle => {
            modulate::scruff_struggle_mod(ctx.personality, lively, ctx.needs, ctx.recent_pet_60s)
        }
        MicroId::HeldCurl => modulate::held_curl_mod(ctx.personality, lively, ctx.needs),
        MicroId::TailGlance => modulate::tail_glance_mod(ctx.personality, lively, ctx.needs),
        MicroId::Stumble => modulate::stumble_mod(
            lively,
            ctx.needs,
            matches!(ctx.host, Behavior::ChaseCursor | Behavior::ChasePeer),
        ),
        MicroId::KeyboardMash => modulate::keyboard_mash_mod(lively, ctx.activity),
        MicroId::LedgeDangle => {
            modulate::ledge_dangle_mod(ctx.personality, lively, ctx.near_window_ledge)
        }
        _ => 1.0,
    };
    base * modulate::micro_affect_factor(ctx.affect, id)
}

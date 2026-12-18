//! 自主日常动作候选池的门控状态诊断快照（`ambient_pool_status`）与静默原因文案辅助。

use crate::time::MonoMs;

use super::{
    AmbientAction, AmbientPolicy, AmbientPoolDebug, AmbientSlotStatus, Behavior, BehaviorState,
    Context, WanderFrequency, focus_ambient_factor, modulate, sanitize_weight,
};

/// 按 `has_fullscreen` / `in_meeting` 生成静默拦截原因文案，避免会议场景误报「全屏安静」。
pub(super) fn quiet_reason(ctx: &Context) -> &'static str {
    match (ctx.perception.has_fullscreen(), ctx.perception.in_meeting()) {
        (true, true) => "全屏/会议",
        (false, true) => "会议静默",
        _ => "全屏安静",
    }
}

pub(super) fn ambient_pool_status(
    state: &BehaviorState,
    now: MonoMs,
    ctx: &Context,
) -> AmbientPoolDebug {
    let quiet = state.ambient_policy(ctx) == AmbientPolicy::Quiet;
    let q_reason = quiet_reason(ctx);
    let dnd = ctx.do_not_disturb;
    let phase = state.day_phase();
    let cfac = |a: AmbientAction| {
        modulate::sleep_action_factor(a, ctx.needs.fatigue, phase)
            * super::super::affect_weight_multiplier(ctx.affect, a.behavior())
    };
    let variety = |b: Behavior| -> f32 {
        if ctx.use_fixed_action_weights {
            1.0
        } else {
            state.variety_factor(b, now)
        }
    };

    let eval = |action: AmbientAction| -> (bool, f32, String) {
        let b = action.behavior();
        match action {
            AmbientAction::Walk => {
                if state.wander == WanderFrequency::Off {
                    (false, 0.0, "已关散步".into())
                } else if quiet {
                    (false, 0.0, q_reason.into())
                } else if dnd && ctx.dnd_span.is_none() {
                    (false, 0.0, "无空白区".into())
                } else if state.wander_idle_ms < state.wander_target_ms {
                    let rem = state.wander_target_ms.saturating_sub(state.wander_idle_ms);
                    (false, 0.0, format!("等待 {}s", rem.div_ceil(1000)))
                } else {
                    (
                        true,
                        sanitize_weight(
                            ctx.action_weights.walk
                                * variety(b)
                                * cfac(action)
                                * focus_ambient_factor(ctx, action),
                        ),
                        String::new(),
                    )
                }
            }
            AmbientAction::Jump => {
                if quiet {
                    (false, 0.0, q_reason.into())
                } else if dnd {
                    (false, 0.0, "免打扰".into())
                } else if !ctx.window_terrain {
                    (false, 0.0, "已关地形".into())
                } else if state.wander == WanderFrequency::Off {
                    (false, 0.0, "已关散步".into())
                } else if ctx.needs.fatigue > 75.0 {
                    (false, 0.0, "疲劳>75".into())
                } else if !state.runner.cooldowns.is_action_ready(Behavior::Jump, now) {
                    let rem = state
                        .runner
                        .cooldowns
                        .remaining_action_ms(Behavior::Jump, now);
                    (false, 0.0, format!("冷却 {}s", rem.div_ceil(1000)))
                } else if state.autonomous_jump_candidates(now, ctx).is_empty() {
                    (false, 0.0, "无稳定窗".into())
                } else {
                    (
                        true,
                        sanitize_weight(
                            ctx.action_weights.jump
                                * variety(b)
                                * cfac(action)
                                * focus_ambient_factor(ctx, action),
                        ),
                        String::new(),
                    )
                }
            }
            AmbientAction::Groom | AmbientAction::Yawn => {
                if quiet && !b.spec().allow_in_quiet {
                    (false, 0.0, q_reason.into())
                } else if !state.runner.cooldowns.is_action_ready(b, now) {
                    let rem = state.runner.cooldowns.remaining_action_ms(b, now);
                    (false, 0.0, format!("冷却 {}s", rem.div_ceil(1000)))
                } else {
                    let factor = if action == AmbientAction::Groom {
                        state.groom_weight_factor(now, ctx)
                    } else {
                        variety(b)
                    };
                    (
                        true,
                        sanitize_weight(
                            ctx.action_weights.for_action(action) * factor * cfac(action),
                        ),
                        String::new(),
                    )
                }
            }
            AmbientAction::Idle => (
                true,
                sanitize_weight(ctx.action_weights.idle * cfac(action)),
                String::new(),
            ),
        }
    };

    let raw: [(AmbientAction, bool, f32, String); 5] = AmbientAction::ALL.map(|action| {
        let (eligible, w, reason) = eval(action);
        (action, eligible, w, reason)
    });
    let total: f64 = raw
        .iter()
        .filter(|(_, eligible, _, _)| *eligible)
        .map(|(_, _, w, _)| f64::from(*w))
        .sum();

    let slots = raw.map(|(action, eligible, effective_weight, reason)| {
        // 与 roll_ambient 语义严格同源：零权重候选项视为不可抽样（eligible=false, pct=None）；
        // 仅当全部候选项总权重 <= 0.0 时按 roll_ambient 兜底规则保留 Idle = 100%。
        if eligible && effective_weight <= 0.0 {
            if action == AmbientAction::Idle && total <= 0.0 {
                AmbientSlotStatus {
                    action,
                    eligible: true,
                    effective_weight,
                    pct: Some(100.0),
                    reason,
                }
            } else {
                AmbientSlotStatus {
                    action,
                    eligible: false,
                    effective_weight: 0.0,
                    pct: None,
                    reason: "权重为0".into(),
                }
            }
        } else {
            let pct = if !eligible || total <= 0.0 {
                None
            } else {
                Some(((f64::from(effective_weight) / total) * 100.0) as f32)
            };
            AmbientSlotStatus {
                action,
                eligible,
                effective_weight,
                pct,
                reason,
            }
        }
    });
    AmbientPoolDebug { slots }
}

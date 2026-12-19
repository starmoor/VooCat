//! World 层动作风味台词（`Flavor`）门控、冷却与同拍仲裁测试。
//! 子模块导航：落地提示与 `Perform` 衔接用例 `landing_and_perform`、同拍压制 `Flavor` 回归 `observe_suppress`。

use super::*;

#[cfg(test)]
mod landing_and_perform;
#[cfg(test)]
mod observe_suppress;

fn world() -> World {
    World::new(
        Point::new(100, 100),
        Point::new(192, 192),
        Rect::new(0, 0, 1920, 1040),
        1,
    )
}

#[cfg(test)]
mod r9b_flavor_tests {
    use super::*;

    #[test]
    fn inv_a7_speech_gate_suppresses_busy_sleep_quiet_away_cover_and_onboard() {
        use crate::{
            apps::Category,
            behavior::{FLAVOR_SPEECH_MS, SpeechCue},
            mind::{FlavorReason, Reason},
            onboard::OnboardAct,
            perceive::{Presence, WindowInfo},
        };

        let cue = SpeechCue {
            reason: FlavorReason::Sneeze,
            chance: 1.0,
            cooldown_ms: 120_000,
        };
        let mut w = world();
        // 气泡被占时（含截止时刻）不覆盖。
        w.say("先说完这句", MonoMs(1_000), 3_000);
        assert!(w.try_emit_flavor(cue, MonoMs(1_000)).is_none());
        assert!(w.try_emit_flavor(cue, MonoMs(4_000)).is_none());
        // Away / Locked / NaN / 0 概率均拦截。
        assert!(
            w.behavior
                .try_flavor(cue, MonoMs(5_000), Presence::Away, false)
                .is_none()
        );
        assert!(
            w.behavior
                .try_flavor(cue, MonoMs(5_000), Presence::Locked, false)
                .is_none()
        );
        for bad in [0.0, f32::NAN, -0.5] {
            let bad_cue = SpeechCue { chance: bad, ..cue };
            assert!(w.try_emit_flavor(bad_cue, MonoMs(5_000)).is_none());
        }
        // 全屏 Quiet 拦截，移除后恢复。
        w.perception.windows.push(WindowInfo {
            id: 1,
            pid: 1,
            rect: Rect::new(0, 0, 1920, 1080),
            title: "game".into(),
            app: "game.exe".into(),
            category: Category::Other,
            minimized: false,
            fullscreen: true,
        });
        assert!(w.try_emit_flavor(cue, MonoMs(5_000)).is_none());
        w.perception.windows.clear();

        // 密码框捂眼期间拦截。
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(5_000),
        });
        assert_eq!(w.cover_phase(), CoverPhase::Covering);
        assert!(w.try_emit_flavor(cue, MonoMs(5_000)).is_none());

        // 睡眠中拦截且不唤醒。
        let mut ws = world();
        ws.behavior.current = Behavior::Sleep;
        assert!(ws.try_emit_flavor(cue, MonoMs(5_000)).is_none());
        assert_eq!(ws.behavior(), Behavior::Sleep);

        // 开箱流程中拦截。
        let mut wo = world();
        wo.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: false,
            name: "橘子".into(),
            now: MonoMs(1_000),
        });
        assert!(wo.is_onboarding());
        assert!(wo.try_emit_flavor(cue, MonoMs(2_000)).is_none());

        // 气泡过期后正常放出，带空文案与标准时长。
        let mut ok_w = world();
        ok_w.say("短句", MonoMs(1_000), 3_000);
        let eff = ok_w.try_emit_flavor(cue, MonoMs(4_001));
        assert!(matches!(
            eff,
            Some(Effect::Speak {
                ref text,
                ms,
                reason: Reason::Flavor(FlavorReason::Sneeze),
            }) if text.is_empty() && ms == FLAVOR_SPEECH_MS
        ));
    }

    #[test]
    fn inv_a7_flavor_per_reason_and_global_cooldowns_use_mono_ms() {
        use crate::{
            behavior::{FLAVOR_GLOBAL_COOLDOWN_MS, SpeechCue},
            mind::FlavorReason,
            perceive::Presence,
        };

        let sneeze = SpeechCue {
            reason: FlavorReason::Sneeze,
            chance: 1.0,
            cooldown_ms: 120_000,
        };
        let yawn = SpeechCue {
            reason: FlavorReason::Yawn,
            chance: 1.0,
            cooldown_ms: 180_000,
        };
        let mut w = world();
        let t0 = 10_000u64;
        assert_eq!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t0), Presence::Active, false),
            Some(FlavorReason::Sneeze)
        );
        // 全局 45s 冷却内其他类别也被拦。
        assert!(
            w.behavior
                .try_flavor(
                    yawn,
                    MonoMs(t0 + FLAVOR_GLOBAL_COOLDOWN_MS - 1),
                    Presence::Active,
                    false,
                )
                .is_none()
        );
        // 满 45s 后同类仍受 120s 冷却限制，异类放行。
        let t_global = t0 + FLAVOR_GLOBAL_COOLDOWN_MS;
        assert!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t_global), Presence::Active, false)
                .is_none()
        );
        assert_eq!(
            w.behavior
                .try_flavor(yawn, MonoMs(t_global), Presence::Idle, false),
            Some(FlavorReason::Yawn)
        );
        // 同类满 120s 前仍拦，满 120s 后放行。
        assert!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t0 + 119_999), Presence::Active, false)
                .is_none()
        );
        assert_eq!(
            w.behavior
                .try_flavor(sneeze, MonoMs(t0 + 120_000), Presence::Active, false),
            Some(FlavorReason::Sneeze)
        );
        // MonoMs::MAX 饱和加法不溢出。
        let mut wmax = world();
        assert_eq!(
            wmax.behavior
                .try_flavor(sneeze, MonoMs(u64::MAX), Presence::Active, false),
            Some(FlavorReason::Sneeze)
        );
    }
}

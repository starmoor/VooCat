//! 声音门控静音策略、全局间隔与分音效冷却单元测试。

use super::*;

fn normal_ctx() -> SoundGateContext {
    SoundGateContext::default()
}

#[test]
fn mute_gates_block_sound_and_onboard_overrides_quiet_only() {
    let mut gate = SoundGate::new();
    let quiet = SoundGateContext {
        quiet: true,
        ..Default::default()
    };
    let dnd = SoundGateContext {
        do_not_disturb: true,
        ..Default::default()
    };
    let pwd = SoundGateContext {
        password_focus: true,
        ..Default::default()
    };
    assert!(
        gate.try_emit(SoundCue::Meow, 0.8, MonoMs(100), quiet)
            .is_none()
    );
    assert!(
        gate.try_emit(SoundCue::Meow, 0.8, MonoMs(100), dnd)
            .is_none()
    );
    assert!(
        gate.try_emit(SoundCue::Meow, 0.8, MonoMs(100), pwd)
            .is_none()
    );

    // 开箱期间绕过普通 quiet，但仍严格服从勿扰与密码框静音。
    let ob_quiet = SoundGateContext {
        quiet: true,
        onboarding: true,
        ..Default::default()
    };
    assert_eq!(
        gate.try_emit(SoundCue::EngraveTick, 0.75, MonoMs(200), ob_quiet),
        Some(Effect::PlaySound {
            cue: SoundCue::EngraveTick,
            gain: 0.75,
        })
    );
    let ob_dnd = SoundGateContext {
        do_not_disturb: true,
        onboarding: true,
        ..Default::default()
    };
    let ob_pwd = SoundGateContext {
        password_focus: true,
        onboarding: true,
        ..Default::default()
    };
    assert!(
        gate.try_emit(SoundCue::EngraveTick, 0.75, MonoMs(1000), ob_dnd)
            .is_none()
    );
    assert!(
        gate.try_emit(SoundCue::EngraveTick, 0.75, MonoMs(1000), ob_pwd)
            .is_none()
    );
}

#[test]
fn global_gap_and_per_cue_cooldown_throttle_spam() {
    let mut gate = SoundGate::new();
    assert!(
        gate.try_emit(SoundCue::Meow, 0.8, MonoMs(1_000), normal_ctx())
            .is_some()
    );
    // 59ms 内即便切换其他普通音效也被全局最小间隔拦截。
    assert!(
        gate.try_emit(SoundCue::Jump, 0.7, MonoMs(1_059), normal_ctx())
            .is_none()
    );
    // 满 60ms 放行其他音效。
    assert!(
        gate.try_emit(SoundCue::Jump, 0.7, MonoMs(1_060), normal_ctx())
            .is_some()
    );
    // 45ms 放行刻字/敲击类高频音效。
    assert!(
        gate.try_emit(SoundCue::KeyTap, 0.35, MonoMs(1_104), normal_ctx())
            .is_none()
    );
    assert!(
        gate.try_emit(SoundCue::KeyTap, 0.35, MonoMs(1_105), normal_ctx())
            .is_some()
    );
    // 同类冷却：Meow 未满 4000ms 拦截，满 4000ms 放行。
    assert!(
        gate.try_emit(SoundCue::Meow, 0.8, MonoMs(4_999), normal_ctx())
            .is_none()
    );
    assert!(
        gate.try_emit(SoundCue::Meow, 0.8, MonoMs(5_000), normal_ctx())
            .is_some()
    );
    // 非法或零音量拦截。
    assert!(
        gate.try_emit(SoundCue::Chime, 0.0, MonoMs(9_000), normal_ctx())
            .is_none()
    );
    assert!(
        gate.try_emit(SoundCue::Chime, f32::NAN, MonoMs(9_000), normal_ctx())
            .is_none()
    );
}

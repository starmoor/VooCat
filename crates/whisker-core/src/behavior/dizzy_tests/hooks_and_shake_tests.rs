//! 晕眩共享触发钩子、隐私捂眼清除、极端坐标防护与剧烈拖拽甩动触发测试。

use super::*;
use crate::{
    behavior::{DIZZY_DEFAULT_MS, sample_preview_dizzy},
    event::Event,
    perceive::MouseKind,
    pose::{CAT_TOP, HEAD_CENTER},
    time::UnixMs,
    world::World,
};

#[test]
fn shared_trigger_hook_and_world_privacy_clear() {
    let work = Rect::new(0, 0, 1920, 1040);
    let pos = Point::new(500, 1040 - 288);
    let size = Point::new(192, 288);
    let mut w = World::new(pos, size, work, 7);
    let head = Point::new(
        pos.x + HEAD_CENTER.0 as i32,
        pos.y + (CAT_TOP + HEAD_CENTER.1) as i32,
    );
    let mut mono = 1000u64;
    // 用 Event::Cursor（不发 Event::Mouse）验证 World 轮询光标同样能触发。
    for i in 0..=64 {
        let theta = 2.6 * TAU * (i as f32 / 64.0);
        let c = Point::new(
            head.x + (theta.cos() * 68.0).round() as i32,
            head.y + (theta.sin() * 68.0).round() as i32,
        );
        mono += 33;
        w.handle(Event::Cursor {
            pos: c,
            on_body: false,
        });
        w.handle(Event::Tick { now: MonoMs(mono) });
    }
    assert!(w.pose(MonoMs(mono)).dizzy > 0.0, "World 轮询光标应触发晕眩");

    // 密码框聚焦后立即清除晕眩。
    mono += 16;
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(mono),
    });
    assert_eq!(w.pose(MonoMs(mono)).dizzy, 0.0, "隐私捂眼应清除晕眩");

    // 捂眼期间绕圈不触发。
    for i in 0..=64 {
        let theta = 3.0 * TAU * (i as f32 / 64.0);
        let c = Point::new(
            head.x + (theta.cos() * 68.0).round() as i32,
            head.y + (theta.sin() * 68.0).round() as i32,
        );
        mono += 33;
        w.handle(Event::Mouse {
            pos: c,
            kind: MouseKind::Move,
            now: MonoMs(mono),
        });
        w.handle(Event::Observe {
            now: UnixMs(1_700_000_000_000 + mono),
            mono: MonoMs(mono),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
    }
    assert_eq!(w.pose(MonoMs(mono)).dizzy, 0.0, "隐私捂眼期间不应触发晕眩");

    // 独立共享入口供剧烈甩动反应在非睡眠态直接调用。
    let mut h = Harness::new(1.0);
    h.state.start_drag(Some(MonoMs(h.now)));
    h.state.trigger_dizzy(MonoMs(h.now), DIZZY_DEFAULT_MS, -1.0);
    assert!(h.state.is_dizzy());
    h.step_cursor(None, 250);
    let pose = h.state.pose(MonoMs(h.now), &Pose::default());
    assert!(pose.dizzy > 0.5);
    assert_eq!(h.state.current, Behavior::Held, "被拎起时不应强退 Held");

    // 预览采样在峰值段返回有限且非零的晕眩强度。
    let preview = sample_preview_dizzy(0.95);
    assert!(preview.dizzy > 0.99 && preview.dizzy_phase.is_finite());
}

#[test]
fn dizzy_handles_extreme_coords_and_zero_duration_safely() {
    let mut h = Harness::new(1.0);
    h.step_cursor(Some(Point::new(i32::MAX, i32::MIN)), 33);
    h.step_cursor(Some(Point::new(i32::MIN, i32::MAX)), 33);
    assert!(!h.state.is_dizzy());

    h.state.trigger_dizzy(MonoMs(h.now), 0, f32::NAN);
    assert!(h.state.is_dizzy());
    h.step_cursor(None, 100);
    let pose = h.state.pose(MonoMs(h.now), &Pose::default());
    assert!(pose.dizzy.is_finite() && pose.dizzy_phase.is_finite());
    assert!(h.state.frame_rate_tier() == crate::behavior::FrameRateTier::Full60);
    assert!(h.state.has_heading());

    // duration_ms 接近或等于 u64::MAX 时不应在内层加法溢出，且冷却水位饱和至 u64::MAX。
    for dur in [u64::MAX, u64::MAX - 1] {
        let mut big = Harness::new(1.0);
        big.state.trigger_dizzy(MonoMs(big.now), dur, 1.0);
        assert!(big.state.is_dizzy());
        big.step_cursor(None, 250);
        let p = big.state.pose(MonoMs(big.now), &Pose::default());
        assert!(p.dizzy.is_finite() && p.dizzy_phase.is_finite());
        big.state.clear_dizzy();
        big.orbit(3.0, 64, 64.0, 33, 1.0);
        assert!(
            !big.state.is_dizzy(),
            "dur={dur} 饱和冷却期内不应立刻复触发"
        );
    }

    // 显式触发与 enter.rs 清理口径对称：Sleep / Jump / Peek 下直接忽略。
    for blocked in [Behavior::Sleep, Behavior::Jump, Behavior::Peek] {
        let mut b = Harness::new(1.0);
        b.state.current = blocked;
        b.state.trigger_dizzy(MonoMs(b.now), DIZZY_DEFAULT_MS, 1.0);
        assert!(!b.state.is_dizzy(), "{blocked:?} 不应允许显式触发晕眩");
        assert!(b.state.take_flavor_cue().is_none());
    }
}

#[test]
fn violent_drag_shake_triggers_dizzy_and_world_fear_impulse() {
    let mut h = Harness::new(1.0);
    h.state.start_drag(Some(MonoMs(h.now)));
    // 温和拖动不累计甩动能量也不触发晕眩。
    for _ in 0..40 {
        h.now += 16;
        assert!(!h.state.step_drag_shake(MonoMs(h.now), 16, [180.0, 40.0]));
    }
    assert_eq!(h.state.drag_shake_intensity(), 0.0);
    assert!(!h.state.is_dizzy());

    // 非有限加速度安全衰减不崩溃。
    h.now += 16;
    assert!(
        !h.state
            .step_drag_shake(MonoMs(h.now), 16, [f32::NAN, f32::INFINITY])
    );

    // 剧烈左右甩动：先抬升甩动强度（炸毛/飞机耳），持续后触发共享晕眩。
    let mut saw_mid_shake = false;
    let mut triggered = false;
    for i in 0..90 {
        h.now += 16;
        let dir = if i % 4 < 2 { 1.0 } else { -1.0 };
        if h.state
            .step_drag_shake(MonoMs(h.now), 16, [dir * 960.0, 0.0])
        {
            triggered = true;
            break;
        }
        if h.state.drag_shake_intensity() > 0.2 {
            let p = h.state.pose(MonoMs(h.now), &Pose::default());
            assert!(p.fur_puff > 0.1, "剧烈甩动途中应伴随短暂炸毛");
            saw_mid_shake = true;
        }
    }
    assert!(saw_mid_shake, "触发前应观测到中间甩动强度");
    assert!(
        triggered && h.state.is_dizzy(),
        "持续剧烈甩动应触发共享晕眩"
    );
    assert_eq!(h.state.current, Behavior::Held, "触发晕眩不应强退 Held");

    // 端到端 World：DragStart + 真实频率（~3.9 Hz）来回剧烈拖拽触发晕眩并叠加恐惧情绪脉冲。
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(600, 500), Point::new(192, 288), work, 9);
    let mut mono = 2000u64;
    w.handle(Event::Tick { now: MonoMs(mono) });
    w.handle(Event::DragStart {
        pos: Point::new(696, 620),
    });
    let fear_after_grab = w.affect().fear;
    for i in 0..160 {
        let dx = if i % 16 < 8 { 28 } else { -28 };
        w.handle(Event::DragDelta { dx, dy: 0 });
        mono += 16;
        w.handle(Event::Tick { now: MonoMs(mono) });
        if w.pose(MonoMs(mono)).dizzy > 0.0 {
            break;
        }
    }
    assert!(w.pose(MonoMs(mono)).dizzy > 0.0, "World 剧烈甩动应触发晕眩");
    assert!(
        w.affect().fear > fear_after_grab,
        "剧烈甩动触发晕眩应叠加恐惧情绪脉冲"
    );
}

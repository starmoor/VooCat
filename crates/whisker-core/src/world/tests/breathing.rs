//! 「桌面专注呼吸引导」4-4-4-4 方块呼吸状态机、姿态微动联动、6 类静默门控与玩耍模式互斥单元测试（ID-76）。

use super::*;
use crate::{
    apps::Category,
    behavior::Behavior,
    event::{PeekBoxCommand, YarnCommand},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pose::Pose,
    time::MonoMs,
};

fn make_world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let pos = Point::new(600, work.h - size.y);
    let mut w = World::new(pos, size, work, 2_026_076);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn assert_pose_finite(pose: &Pose, label: &str) {
    let floats = [
        pose.body_dx,
        pose.body_dy,
        pose.body_squash,
        pose.head_dx,
        pose.head_dy,
        pose.head_tilt,
        pose.ear_l,
        pose.ear_r,
        pose.eye_open,
        pose.eye_l,
        pose.eye_r,
        pose.brow_press,
        pose.brow_tilt,
        pose.lower_lid,
        pose.gaze_x,
        pose.gaze_y,
        pose.blush,
        pose.tail_lift,
        pose.tail_wag,
        pose.neck_stretch,
        pose.body_tilt,
    ];
    for (idx, v) in floats.iter().enumerate() {
        assert!(v.is_finite(), "{label} 姿态浮点字段 #{idx} 非有限值：{v}");
    }
    assert!(
        (0.0..=1.0).contains(&pose.eye_open),
        "{label} eye_open 越界：{}",
        pose.eye_open
    );
    assert!(
        (0.0..=1.0).contains(&pose.lower_lid),
        "{label} lower_lid 越界：{}",
        pose.lower_lid
    );
    assert!(
        (0.0..=1.0).contains(&pose.blush),
        "{label} blush 越界：{}",
        pose.blush
    );
}

#[test]
fn breathing_4444_phase_progression_and_natural_completion() {
    let mut w = make_world();
    let init = w.breathing_snapshot();
    assert!(!init.active);
    assert_eq!(init.cycle, 0);
    assert_eq!(init.remaining_secs, 0);
    assert_eq!(init.total_cycles, BREATHING_DEFAULT_CYCLES);

    // 显式开启
    let fx = w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
    assert!(fx.iter().any(|e| matches!(e, Effect::Present)));

    let s0 = w.breathing_snapshot();
    assert!(s0.active);
    assert_eq!(s0.phase, BreathingPhase::Inhale);
    assert_eq!(s0.cycle, 1);
    assert_eq!(s0.total_cycles, 4);
    assert_eq!(s0.remaining_secs, 64);
    assert!((s0.phase_progress - 0.0).abs() < 1e-4);

    // 推进 2s -> Inhale 中段
    w.handle(Event::Tick { now: MonoMs(3_000) });
    let s_mid = w.breathing_snapshot();
    assert_eq!(s_mid.phase, BreathingPhase::Inhale);
    assert!((s_mid.phase_progress - 0.5).abs() < 1e-3);
    assert_eq!(s_mid.remaining_secs, 62);

    // 再推进 2s -> 进入 HoldIn
    w.handle(Event::Tick { now: MonoMs(5_000) });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::HoldIn);
    assert_eq!(w.breathing_snapshot().remaining_secs, 60);

    // 再推进 4s -> 进入 Exhale
    w.handle(Event::Tick { now: MonoMs(9_000) });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::Exhale);
    assert_eq!(w.breathing_snapshot().remaining_secs, 56);

    // 再推进 4s -> 进入 HoldOut
    w.handle(Event::Tick {
        now: MonoMs(13_000),
    });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::HoldOut);
    assert_eq!(w.breathing_snapshot().remaining_secs, 52);

    // 再推进 4s -> 进入第 2 轮 Inhale
    w.handle(Event::Tick {
        now: MonoMs(17_000),
    });
    let s_c2 = w.breathing_snapshot();
    assert_eq!(s_c2.cycle, 2);
    assert_eq!(s_c2.phase, BreathingPhase::Inhale);
    assert_eq!(s_c2.remaining_secs, 48);

    // 继续走完剩余 3 轮（48s），最后一拍自然结束并给出温和放松反馈
    let mut now = 17_000_u64;
    let mut got_speak = false;
    for _ in 0..48 {
        now += 1_000;
        let step_fx = w.handle(Event::Tick { now: MonoMs(now) });
        if step_fx
            .iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if !text.is_empty()))
        {
            got_speak = true;
        }
    }
    let done = w.breathing_snapshot();
    assert!(!done.active, "4 轮结束后应自动退出");
    assert_eq!(done.remaining_secs, 0);
    assert_eq!(done.cycle, 0);
    assert!(got_speak, "自然结束时应发出温和放松气泡");
}

#[test]
fn breathing_manual_toggle_and_early_cancel() {
    let mut w = make_world();
    // Toggle None：开启
    w.handle(Event::ToggleBreathingGuide { enable: None });
    assert!(w.breathing_active());

    // 推进 3 秒后手动提前关闭
    w.handle(Event::Tick { now: MonoMs(4_000) });
    assert!(w.breathing_active());
    let fx = w.handle(Event::ToggleBreathingGuide {
        enable: Some(false),
    });
    assert!(fx.iter().any(|e| matches!(e, Effect::Present)));
    assert!(!w.breathing_active());
    assert_eq!(w.breathing_snapshot().remaining_secs, 0);

    // 再次 Toggle None 开启 -> 再 Toggle None 关闭
    w.handle(Event::ToggleBreathingGuide { enable: None });
    assert!(w.breathing_active());
    w.handle(Event::ToggleBreathingGuide { enable: None });
    assert!(!w.breathing_active());
}

#[test]
fn breathing_six_quiet_and_privacy_gates_refuse_and_abort() {
    // 1. PasswordFocus / 隐私捂眼
    {
        let mut w = make_world();
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(2_000),
        });
        assert!(!w.breathing_active(), "密码框焦点应立即静默中止呼吸引导");
        // 聚焦期间拒绝启动
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(!w.breathing_active());
    }

    // 2. Fullscreen
    {
        let mut w = make_world();
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        w.handle(Event::Windows(vec![WindowInfo {
            id: 42,
            pid: 420,
            app: "game.exe".into(),
            title: "Full".into(),
            category: Category::Game,
            rect: Rect::new(0, 0, 1920, 1080),
            fullscreen: true,
            minimized: false,
        }]));
        assert!(!w.breathing_active(), "全屏窗口应立即静默中止呼吸引导");
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(!w.breathing_active());
    }

    // 3. Onboard
    {
        let mut w = make_world();
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        w.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: false,
            name: "小橘".into(),
            now: MonoMs(2_000),
        });
        assert!(!w.breathing_active(), "开箱引导应立即中止呼吸引导");
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(!w.breathing_active());
    }

    // 4. Depart
    {
        let mut w = make_world();
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        w.handle(Event::RequestQuit {
            reason: "测试退场".into(),
            now: MonoMs(2_000),
        });
        assert!(!w.breathing_active(), "退场离场应立即中止呼吸引导");
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(!w.breathing_active());
    }

    // 5. Dragged / Held
    {
        let mut w = make_world();
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        w.handle(Event::DragStart {
            pos: Point::new(650, 800),
        });
        assert!(!w.breathing_active(), "被拎起拖拽应立即中止呼吸引导");
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(!w.breathing_active());
    }

    // 6. Sleep
    {
        let mut w = make_world();
        w.behavior.current = Behavior::Sleep;
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(!w.breathing_active(), "睡眠态应拒绝启动呼吸引导");

        w.behavior.current = Behavior::Idle;
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        w.behavior.current = Behavior::Sleep;
        w.handle(Event::Tick { now: MonoMs(2_000) });
        assert!(!w.breathing_active(), "中途入睡应立即静默中止呼吸引导");
    }
}

#[test]
fn breathing_mutually_exclusive_with_play_modes() {
    // Laser <-> Breathing
    {
        let mut w = make_world();
        w.handle(Event::LaserMode(true));
        assert!(w.laser_active());
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        assert!(!w.laser_active(), "启动呼吸引导应退出激光逗猫");

        w.handle(Event::LaserMode(true));
        assert!(w.laser_active());
        assert!(!w.breathing_active(), "开启激光逗猫应退出呼吸引导");
    }

    // PeekBox <-> Breathing
    {
        let mut w = make_world();
        w.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(w.peek_box_active());
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        assert!(!w.peek_box_active(), "启动呼吸引导应退出钻纸箱");

        w.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(w.peek_box_active());
        assert!(!w.breathing_active(), "钻纸箱启动应退出呼吸引导");
    }

    // YarnBall <-> Breathing
    {
        let mut w = make_world();
        w.handle(Event::YarnBall(YarnCommand::Spawn));
        assert!(w.yarn_active());
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        assert!(!w.yarn_active(), "启动呼吸引导应退出毛线球");

        w.handle(Event::YarnBall(YarnCommand::Spawn));
        assert!(w.yarn_active());
        assert!(!w.breathing_active(), "生成毛线球应退出呼吸引导");
    }

    // WaterBowl <-> Breathing
    {
        let mut w = make_world();
        w.handle(Event::DrinkTogether);
        assert!(w.water_bowl_snapshot().active);
        w.handle(Event::ToggleBreathingGuide { enable: Some(true) });
        assert!(w.breathing_active());
        assert!(!w.water_bowl_snapshot().active, "启动呼吸引导应退出小水碗");

        w.handle(Event::DrinkTogether);
        assert!(w.water_bowl_snapshot().active);
        assert!(!w.breathing_active(), "触发小水碗喝水应退出呼吸引导");
    }
}

#[test]
fn breathing_pose_overlay_is_distinct_and_strictly_finite_across_all_phases() {
    let mut w = make_world();
    w.handle(Event::ToggleBreathingGuide { enable: Some(true) });

    // Inhale 中段
    w.handle(Event::Tick { now: MonoMs(3_000) });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::Inhale);
    let p_inhale = w.pose(MonoMs(3_000));
    assert_pose_finite(&p_inhale, "inhale");

    // HoldIn 中段
    w.handle(Event::Tick { now: MonoMs(7_000) });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::HoldIn);
    let p_hold_in = w.pose(MonoMs(7_000));
    assert_pose_finite(&p_hold_in, "hold_in");

    // Exhale 末段（轻眯眼放松）
    w.handle(Event::Tick {
        now: MonoMs(12_000),
    });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::Exhale);
    let p_exhale = w.pose(MonoMs(12_000));
    assert_pose_finite(&p_exhale, "exhale");
    assert!(
        p_exhale.eye_open < p_inhale.eye_open,
        "呼气阶段应呈现比吸气更柔和的轻眯眼放松：inhale={} exhale={}",
        p_inhale.eye_open,
        p_exhale.eye_open
    );

    // HoldOut 中段
    w.handle(Event::Tick {
        now: MonoMs(15_000),
    });
    assert_eq!(w.breathing_snapshot().phase, BreathingPhase::HoldOut);
    let p_hold_out = w.pose(MonoMs(15_000));
    assert_pose_finite(&p_hold_out, "hold_out");
}

//! 分段注视与输密码捂眼状态机单元测试。

use super::{
    cover::{COVER_RAISE_MS, LOWER_DURATION_MS, PEEK_DURATION_MS},
    *,
};
use crate::behavior::Behavior;

fn base_input(now: u64) -> GazeInput {
    GazeInput {
        now: MonoMs(now),
        anchor: Point::new(1500, 900),
        cursor: Some(Point::new(800, 500)),
        cursor_speed: 0.0,
        active_window: Some(Rect::new(100, 100, 900, 600)),
        presence: Presence::Active,
        override_mode: GazeOverride::Auto,
        input_available: true,
        covering_eyes: false,
        mode: GazeMode::Cursor,
        scale: 1.0,
        action_default: None,
        allow_near_cursor: true,
        facing_left: false,
    }
}

#[test]
fn active_and_idle_duty_cycles_and_target_weights_match_spec() {
    // 离线回放 10 分钟（600 秒，每拍 50ms），验证注视时间占比与各目标权重落在实际范围内。
    let step_ms = 50u64;
    let total_steps = 600_000 / step_ms;

    let mut active_gaze = Gaze::new(42);
    let (mut rest, mut cursor, mut window, mut ambient) = (0u64, 0u64, 0u64, 0u64);
    let mut active_fixation_lens = Vec::new();
    let mut active_gap_lens = Vec::new();
    let mut cur_state_start = 0u64;
    let mut prev_looking = false;

    for i in 0..total_steps {
        let now = i * step_ms;
        active_gaze.tick(base_input(now));
        let t = active_gaze.target();
        let looking = t != GazeTarget::Rest;
        if i > 0 && looking != prev_looking {
            let len = now - cur_state_start;
            if prev_looking {
                active_fixation_lens.push(len);
            } else {
                active_gap_lens.push(len);
            }
            cur_state_start = now;
        }
        prev_looking = looking;
        match t {
            GazeTarget::Rest => rest += 1,
            GazeTarget::Cursor => cursor += 1,
            GazeTarget::ActiveWindow => window += 1,
            GazeTarget::Ambient => ambient += 1,
            GazeTarget::Action => {}
            GazeTarget::External(_) => unreachable!(),
        }
    }

    let looking = cursor + window + ambient;
    let look_ratio = looking as f64 / total_steps as f64;
    assert!(
        (0.62..=0.78).contains(&look_ratio),
        "活跃时注视占比应约 70%，实测 {:.1}% (rest={rest}, looking={looking})",
        look_ratio * 100.0
    );
    let cursor_share = cursor as f64 / looking as f64;
    let window_share = window as f64 / looking as f64;
    let ambient_share = ambient as f64 / looking as f64;
    assert!(
        cursor_share > 0.50 && cursor_share < 0.65,
        "光标占比应 >50%，实测 {:.1}%",
        cursor_share * 100.0
    );
    assert!(
        (0.22..=0.38).contains(&window_share),
        "活动窗口占比应约 30%，实测 {:.1}%",
        window_share * 100.0
    );
    assert!(
        (0.08..=0.22).contains(&ambient_share),
        "随机扫视占比应约 15%，实测 {:.1}%",
        ambient_share * 100.0
    );
    // 每次注视 0.6 到 3 秒，停顿不到 1 秒（允许 50ms 步长量化误差）。
    for len in active_fixation_lens {
        assert!(
            (FIXATION_MIN_MS..=FIXATION_MAX_MS + step_ms).contains(&len),
            "注视时长越界：{len}ms"
        );
    }
    for len in active_gap_lens {
        assert!(len <= 1000 + step_ms, "活跃停顿应不到 1 秒，实测 {len}ms");
    }

    // 发呆时约 30% 的时间在看。
    let mut idle_gaze = Gaze::new(99);
    let mut idle_looking = 0u64;
    for i in 0..total_steps {
        let mut input = base_input(i * step_ms);
        input.presence = Presence::Idle;
        idle_gaze.tick(input);
        if idle_gaze.target() != GazeTarget::Rest {
            idle_looking += 1;
        }
    }
    let idle_ratio = idle_looking as f64 / total_steps as f64;
    assert!(
        (0.22..=0.38).contains(&idle_ratio),
        "发呆时注视占比应约 30%，实测 {:.1}%",
        idle_ratio * 100.0
    );
}

#[test]
fn fast_cursor_immediately_snaps_gaze_to_cursor() {
    let mut g = Gaze::new(7);
    // 停顿中光标突然快动，立刻切到看光标。
    let mut input = base_input(0);
    input.cursor_speed = FAST_CURSOR_SPEED + 100.0;
    let vec = g.tick(input);
    assert_eq!(g.target(), GazeTarget::Cursor);
    assert!(vec.0 < -0.5, "光标在左边，眼神应立刻向左：{vec:?}");
}

#[test]
fn chase_pounce_type_sleep_and_external_override_gaze() {
    let mut g = Gaze::new(5);

    // ChaseCursor 锁死光标。
    let mut chase = base_input(100);
    chase.override_mode = Behavior::ChaseCursor.base_gaze_override();
    g.tick(chase);
    assert_eq!(g.target(), GazeTarget::Cursor);

    // Pounce 锁死光标。
    let mut pounce = base_input(200);
    pounce.override_mode = Behavior::Pounce.base_gaze_override();
    g.tick(pounce);
    assert_eq!(g.target(), GazeTarget::Cursor);

    // Type 看向键盘。
    let mut typing = base_input(300);
    typing.override_mode = Behavior::Type.base_gaze_override();
    assert_eq!(g.tick(typing), (0.0, 0.55));

    // Sleep 闭眼回正。
    let mut sleep = base_input(400);
    sleep.override_mode = Behavior::Sleep.base_gaze_override();
    assert_eq!(g.tick(sleep), (0.0, 0.0));
    assert_eq!(g.target(), GazeTarget::Rest);

    // 外部目标（铭牌 / 另一只猫）接口生效。
    let target = Point::new(1900, 900);
    g.set_external(Some(target));
    let vec = g.tick(base_input(500));
    assert_eq!(g.target(), GazeTarget::External(target));
    assert!(vec.0 > 0.3, "外部目标在右边：{vec:?}");
    g.set_external(None);
}

#[test]
fn eye_cover_covers_peeks_lowers_and_never_wakes_sleeping_cat() {
    let mut cover = EyeCover::new();
    // 睡着的猫不叫醒。
    assert!(!cover.set_password_focus(true, true, MonoMs(100)));
    assert_eq!(cover.phase(), CoverPhase::Off);

    // 醒着时进入捂眼。
    assert!(cover.set_password_focus(true, false, MonoMs(1000)));
    assert_eq!(cover.phase(), CoverPhase::Covering);
    assert!(cover.is_active());
    assert!(cover.is_covering());
    assert_eq!(cover.pose_values(MonoMs(1000 + COVER_RAISE_MS)), (1.0, 0.0));

    // 失焦后先偷瞄一眼，再放下爪子回到正常。
    cover.set_password_focus(false, false, MonoMs(2000));
    assert_eq!(cover.phase(), CoverPhase::Peeking);
    assert!(cover.is_active());
    assert!(!cover.is_covering());
    let (c, p) = cover.pose_values(MonoMs(2200));
    assert!(c > 0.5 && p == 1.0);

    // 偷瞄途中再次聚焦密码框，前爪从当前高度顺滑抬回 1.0，不闪回 0.0。
    cover.set_password_focus(true, false, MonoMs(2300));
    assert_eq!(cover.phase(), CoverPhase::Covering);
    let (re_cover, re_peek) = cover.pose_values(MonoMs(2300));
    assert!(re_cover >= 0.65 && re_peek == 0.0, "不应闪回 0：{re_cover}");
    assert_eq!(cover.pose_values(MonoMs(2500)), (1.0, 0.0));

    // 再次失焦走完偷瞄与放爪流程。
    cover.set_password_focus(false, false, MonoMs(2600));
    assert_eq!(cover.phase(), CoverPhase::Peeking);
    cover.tick(MonoMs(2600 + PEEK_DURATION_MS));
    assert_eq!(cover.phase(), CoverPhase::Lowering);

    cover.tick(MonoMs(2600 + PEEK_DURATION_MS + LOWER_DURATION_MS));
    assert_eq!(cover.phase(), CoverPhase::Off);
    assert!(!cover.is_active());
    assert_eq!(cover.pose_values(MonoMs(4000)), (0.0, 0.0));
}

#[test]
fn look_vector_stays_gradual_within_updated_range() {
    let anchor = Point::new(1000, 600);
    // 旧半径(260, 200)处不再提前贴死眼角，新半径(320, 240)及以外才饱和。
    let mid = look_vector(Point::new(1260, 800), anchor, 1.0);
    assert!(
        mid.0 > 0.75 && mid.0 < 0.9,
        "260px 处水平应留有余量：{mid:?}"
    );
    assert!(
        mid.1 > 0.75 && mid.1 < 0.9,
        "200px 处垂直应留有余量：{mid:?}"
    );
    assert_eq!(look_vector(Point::new(1380, 900), anchor, 1.0), (1.0, 1.0));
    let scaled = look_vector(Point::new(1320, 840), anchor, 2.0);
    assert!((scaled.0 - 0.5).abs() < 1e-4 && (scaled.1 - 0.5).abs() < 1e-4);
}

#[test]
fn fixed_gaze_sanitizes_non_finite_and_clamps() {
    let mut gaze = Gaze::new(7);
    let mut input = base_input(0);
    input.override_mode = GazeOverride::Fixed(f32::NAN, f32::INFINITY);
    assert_eq!(gaze.tick(input), (0.0, 0.0));
    input.override_mode = GazeOverride::Fixed(3.5, -2.0);
    assert_eq!(gaze.tick(input), (1.0, -1.0));
}

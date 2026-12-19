//! 动作配合眼神模式单元测试：远距忽略、近距迟滞脱敏、坐标覆写与模式解析。

use super::*;

fn action_input(now: u64, cursor: Option<Point>) -> GazeInput {
    GazeInput {
        now: MonoMs(now),
        anchor: Point::new(1000, 600),
        cursor,
        cursor_speed: 0.0,
        active_window: Some(Rect::new(100, 100, 500, 400)),
        presence: Presence::Active,
        override_mode: GazeOverride::Auto,
        input_available: true,
        covering_eyes: false,
        mode: GazeMode::Action,
        scale: 1.0,
        action_default: None,
        allow_near_cursor: true,
        facing_left: false,
    }
}

#[test]
fn action_mode_ignores_far_and_fast_cursor() {
    let mut g = Gaze::new(7);
    for i in 0..400u64 {
        let mut inp = action_input(i * 50, Some(Point::new(200, 200)));
        inp.cursor_speed = 2500.0;
        g.tick(inp);
        assert_ne!(g.target(), GazeTarget::Cursor, "远距高速光标不应吸引视线");
    }
}

#[test]
fn action_mode_near_cursor_hysteresis_and_boredom() {
    let mut g = Gaze::new(9);
    // 430px 介于进入(380)与离开(480)之间，尚未进入时不看光标。
    g.tick(action_input(100, Some(Point::new(1430, 600))));
    assert_ne!(g.target(), GazeTarget::Cursor);

    // 进入 320px（<=380，旧版阈值外），立刻看光标。
    g.tick(action_input(200, Some(Point::new(1320, 600))));
    assert_eq!(g.target(), GazeTarget::Cursor);

    // 退到 430px（<=480）因迟滞继续保持看光标。
    g.tick(action_input(300, Some(Point::new(1430, 600))));
    assert_eq!(g.target(), GazeTarget::Cursor);

    // 静止超过 3800ms 后脱敏。
    g.tick(action_input(4200, Some(Point::new(1430, 600))));
    assert_ne!(g.target(), GazeTarget::Cursor);

    // 稍微晃动超过 6px 重新吸引视线（442px <= 480）。
    g.tick(action_input(4300, Some(Point::new(1442, 600))));
    assert_eq!(g.target(), GazeTarget::Cursor);

    // 拉远超过 480px（520px）立刻脱离。
    g.tick(action_input(4400, Some(Point::new(1520, 600))));
    assert_ne!(g.target(), GazeTarget::Cursor);
}

#[test]
fn action_mode_point_override_beats_near_cursor_and_uses_default_dir() {
    let mut g = Gaze::new(13);
    let jump_pt = Point::new(700, 400);
    let mut inp = action_input(100, Some(Point::new(1050, 600)));
    inp.override_mode = GazeOverride::Point(jump_pt);
    let v = g.tick(inp);
    assert_eq!(g.target(), GazeTarget::External(jump_pt));
    assert!(v.0 < -0.5, "起跳目标在左侧，应迅速看向左侧：{v:?}");

    let mut def_inp = action_input(200, Some(Point::new(1050, 600)));
    def_inp.allow_near_cursor = false;
    def_inp.action_default = Some((-0.6, 0.2));
    g.tick(def_inp);
    assert_eq!(g.target(), GazeTarget::Action);
}

#[test]
fn gaze_mode_parse_round_trip() {
    assert_eq!(GazeMode::parse("action"), Some(GazeMode::Action));
    assert_eq!(GazeMode::parse("CURSOR"), Some(GazeMode::Cursor));
    assert_eq!(GazeMode::parse("auto"), None);
}

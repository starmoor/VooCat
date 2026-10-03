//! 首次开箱五幕状态机的单元测试，覆盖流程流转、暂停、重播与跳过。

use super::*;

fn area() -> Rect {
    Rect::new(0, 0, 1920, 1040)
}

fn size() -> Point {
    Point::new(192, 288)
}

fn advance(st: &mut OnboardState, start: u64, ms: u64, cursor: Option<Point>) -> OnboardStep {
    let mut last = OnboardStep::default();
    let mut t = start;
    let end = start + ms;
    while t < end {
        t = (t + 100).min(end);
        let s = st.tick(MonoMs(t), cursor, area(), size(), 1.0);
        if s.move_to.is_some() {
            last.move_to = s.move_to;
        }
        if s.progress.is_some() {
            last.progress = s.progress;
        }
        if s.save_name.is_some() {
            last.save_name = s.save_name;
        }
        if s.save_llm {
            last.save_llm = true;
        }
        if s.finished {
            last.finished = true;
        }
    }
    last
}

#[test]
fn full_five_act_flow_completes_and_writes_configs() {
    let (mut st, start_pos) = OnboardState::new(
        OnboardAct::Package,
        false,
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    assert_eq!(start_pos, box_home(area(), size()));
    assert!(!st.visual().show_cat);
    assert!(st.visual().package.is_some());

    // 第一幕结束 -> 进入第二幕逃跑（光标在左侧，猫逃往右下角）。
    advance(&mut st, 0, 2800, Some(Point::new(100, 500)));
    assert_eq!(st.act(), OnboardAct::Flee);
    assert_eq!(st.nest(), Point::new(1920 - 192, 1040 - 288));

    // 逃到角落发抖，说「别、别过来……」。
    advance(&mut st, 2800, 1600, Some(Point::new(100, 500)));
    assert_eq!(st.speech(), Some("别、别过来……"));

    // 光标靠近 300 逻辑像素内 -> 安抚 -> 走回箱边 -> 进入第三幕。
    let near = Point::new(st.nest().x + 96, st.nest().y + 180);
    advance(&mut st, 4400, 200, Some(near));
    assert_eq!(st.act(), OnboardAct::Calm);
    assert_eq!(st.speech(), Some("……你不抓我吗？"));

    let s = advance(&mut st, 4600, 3100, Some(near));
    assert_eq!(st.act(), OnboardAct::Nameplate);
    assert!(s.progress.unwrap().calmed);
    assert!(st.visual().tag.as_ref().unwrap().dimmed);

    // 第三幕取名确认。
    st.handle_input(OnboardInput::FocusNameplate, None, area(), size());
    assert!(!st.visual().tag.as_ref().unwrap().dimmed);
    let s = st.handle_input(
        OnboardInput::ConfirmName {
            name: "小橘".into(),
        },
        None,
        area(),
        size(),
    );
    assert_eq!(s.save_name.as_deref(), Some("小橘"));
    assert_eq!(st.speech(), Some("小橘……是我吗？"));

    // 停留后进入第四幕呼叫喵星。
    advance(&mut st, 7700, 1700, None);
    assert_eq!(st.act(), OnboardAct::Call);
    assert_eq!(st.speech(), Some("喵星……听不见……"));
    assert!(st.visual().call.unwrap().signal < 0.5);

    // 发起呼叫 -> 探活通过 -> 保存 LLM 并进入第五幕。
    st.handle_input(OnboardInput::CallStart, None, area(), size());
    assert!(st.visual().call.unwrap().calling);
    let s = st.handle_input(
        OnboardInput::CallPingResult {
            passed: true,
            ask_keep: false,
            line: "喵星说：欢迎回家，小橘！".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(s.save_llm);
    assert!(st.visual().call.unwrap().signal > 0.5);

    // 停留后进入第五幕落户并结束。
    advance(&mut st, 9400, 2100, None);
    assert_eq!(st.act(), OnboardAct::Settle);
    let s = advance(&mut st, 11500, 5400, None);
    assert!(s.finished);
    assert!(s.progress.unwrap().done);
}

#[test]
fn pause_freezes_timers_and_8s_auto_calms_flee() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    advance(&mut st, 0, 1600, Some(Point::new(0, 0)));
    assert_eq!(st.act(), OnboardAct::Flee);
    // 锁屏暂停 20 秒，计时不应推进。
    st.set_paused(true, MonoMs(1600));
    advance(&mut st, 1600, 20_000, Some(Point::new(0, 0)));
    assert_eq!(st.act(), OnboardAct::Flee);
    st.set_paused(false, MonoMs(21_600));
    // 恢复后再过 8 秒，自动安抚进入 Calm。
    advance(&mut st, 21_600, 8100, Some(Point::new(0, 0)));
    assert_eq!(st.act(), OnboardAct::Calm);
}

#[test]
fn replay_mode_never_writes_configs_or_progress() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        true,
        "旧名字".into(),
        area(),
        size(),
        MonoMs(0),
    );
    let s = st.handle_input(
        OnboardInput::ConfirmName {
            name: "新名字".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(s.save_name.is_none());
    assert!(s.progress.is_none());

    advance(&mut st, 0, 1700, None);
    assert_eq!(st.act(), OnboardAct::Call);
    let s = st.handle_input(
        OnboardInput::CallPingResult {
            passed: true,
            ask_keep: false,
            line: "ok".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(!s.save_llm);
    assert!(s.progress.is_none());
}

#[test]
fn ask_keep_and_three_minute_idle_skip_work() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        false,
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 3 分钟无操作自动跳过取名。
    advance(&mut st, 0, IDLE_SKIP_MS, None);
    assert_eq!(st.speech(), Some("那……先叫我团子吧。"));
    advance(&mut st, IDLE_SKIP_MS, 1700, None);
    assert_eq!(st.act(), OnboardAct::Call);

    // 402/429 后选「先留着」保存配置。
    st.handle_input(OnboardInput::CallStart, None, area(), size());
    let s = st.handle_input(
        OnboardInput::CallPingResult {
            passed: false,
            ask_keep: true,
            line: "喵星电话卡欠费了".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(!s.save_llm);
    assert!(st.ui_snapshot().call_ask_keep);

    let s = st.handle_input(OnboardInput::CallKeep, None, area(), size());
    assert!(s.save_llm);
    assert_eq!(st.speech(), Some("等充上话费再叫你"));
}

#[test]
fn call_act_raises_hind_antenna_and_drops_on_connect_or_skip() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Call,
        false,
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    let idle_pose = st.pose(&Pose::default());
    assert_eq!(idle_pose.mode, BodyMode::Sit);
    assert!(idle_pose.hind_antenna > 0.85);
    assert!(idle_pose.head_dip > 0.6);
    assert!(idle_pose.tongue_out > 0.5);

    st.handle_input(OnboardInput::CallStart, None, area(), size());
    let busy_pose = st.pose(&Pose::default());
    assert_eq!(busy_pose.hind_antenna, 1.0);
    assert_eq!(busy_pose.eye_open, 0.0);
    assert!(busy_pose.tongue_out > 0.9);

    st.handle_input(
        OnboardInput::CallPingResult {
            passed: true,
            ask_keep: false,
            line: "通了".into(),
        },
        None,
        area(),
        size(),
    );
    let connected_pose = st.pose(&Pose::default());
    assert_eq!(connected_pose.hind_antenna, 0.0);
    assert_eq!(connected_pose.tongue_out, 0.0);
    assert!(connected_pose.pupil_scale > 1.1);
    assert!(connected_pose.blush > 0.8);

    let (mut st_skip, _) = OnboardState::new(
        OnboardAct::Call,
        false,
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    st_skip.handle_input(OnboardInput::CallSkip, None, area(), size());
    let skip_pose = st_skip.pose(&Pose::default());
    assert_eq!(skip_pose.hind_antenna, 0.0);
    assert_eq!(skip_pose.tongue_out, 0.0);
}

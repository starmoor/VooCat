//! 首次开箱五幕状态机的单元测试，覆盖流程流转、追逐安抚、暂停、重播与跳过。

use super::*;
use crate::onboard::{
    flee::FLEE_MAX_DODGES,
    package::{PKG_AUTO_OPEN_MS, PKG_LAND_MS, PKG_SHAKE_PERIOD_MS},
};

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
        if s.entered_act.is_some() {
            last.entered_act = s.entered_act;
        }
        if s.finished {
            last.finished = true;
        }
    }
    last
}

fn cat_center(st: &OnboardState) -> Point {
    let p = st.cur_pos();
    Point::new(p.x + size().x / 2, p.y + size().y * 2 / 3)
}

#[test]
fn full_five_act_flow_completes_with_dodge_and_nest() {
    let (mut st, start_pos) = OnboardState::new(
        OnboardAct::Package,
        false,
        String::new(),
        "橘猫\n1岁半".into(),
        area(),
        size(),
        MonoMs(0),
    );
    assert_eq!(start_pos, box_home(area(), size()));
    assert!(!st.visual().show_cat);
    let pkg = st.visual().package.unwrap();
    assert_eq!(pkg.note.as_deref(), Some("橘猫\n1岁半"));

    // 落地后不自动打开，等待点击；用户点击盒子后弹盖并按重力窜向右下角 -> 进入第二幕惊逃。
    advance(&mut st, 0, PKG_LAND_MS + 200, Some(Point::new(100, 500)));
    assert_eq!(st.act(), OnboardAct::Package);
    assert!(st.package.is_waiting_click());
    st.on_cat_click(area(), size());
    let s = advance(&mut st, PKG_LAND_MS + 200, 1600, Some(Point::new(100, 500)));
    assert_eq!(st.act(), OnboardAct::Flee);
    assert_eq!(s.entered_act, Some(OnboardAct::Flee));
    assert_eq!(st.nest(), Point::new(1920 - 192, 1040 - 288));

    // 第二幕僵住结束后停在右下角戒备。
    let mut t = PKG_LAND_MS + 1800;
    advance(&mut st, t, 800, Some(Point::new(100, 500)));
    t += 800;
    assert_eq!(st.speech(), Some("别、别过来……"));

    // 光标追着猫跑：前几次敏捷上蹿下跳躲避，跑累后靠近才安抚。
    let floor_y = area().bottom() - size().y;
    let mut saw_airborne = false;
    for _ in 0..80 {
        let c = cat_center(&st);
        t += 100;
        let step = st.tick(MonoMs(t), Some(c), area(), size(), 1.0);
        if st.cur_pos().y < floor_y {
            saw_airborne = true;
            if floor_y - st.cur_pos().y > 12 {
                assert_eq!(st.pose(&Pose::default()).ground_alpha, 0.0);
            }
        }
        if step.entered_act == Some(OnboardAct::Calm) {
            break;
        }
    }
    assert!(saw_airborne, "第二幕躲避应出现腾空跳跃弧线");
    assert_eq!(st.flee.dodges(), FLEE_MAX_DODGES);
    assert_eq!(st.act(), OnboardAct::Calm);
    assert_eq!(st.speech(), Some("……你不抓我吗？"));

    // 安抚后走回箱边 -> 进入第三幕，包裹仍带寄出便签。
    let s = advance(&mut st, t, 3100, None);
    t += 3100;
    assert_eq!(st.act(), OnboardAct::Nameplate);
    assert!(s.progress.unwrap().calmed);
    assert!(st.visual().tag.as_ref().unwrap().dimmed);
    assert_eq!(
        st.visual().package.as_ref().unwrap().note.as_deref(),
        Some("橘猫\n1岁半")
    );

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
    assert!(st.ui_snapshot().hint.is_empty());

    // 停留后进入第四幕呼叫喵星。
    advance(&mut st, t, 1700, None);
    t += 1700;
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

    // 第五幕不再拖纸箱：先走到角落，再在猫窝里躺下并伸懒腰结束。
    advance(&mut st, t, 2100, None);
    t += 2100;
    assert_eq!(st.act(), OnboardAct::Settle);
    assert!(st.visual().package.is_none());
    assert_eq!(st.pose(&Pose::default()).prop, Prop::None);

    advance(&mut st, t, 1600, None);
    t += 1600;
    assert!(st.visual().package.is_none());
    let lie = st.pose(&Pose::default());
    assert_eq!(lie.mode, BodyMode::Lie);
    assert_eq!(lie.prop, Prop::Nest);

    let s = advance(&mut st, t, 3800, None);
    assert!(s.finished);
    assert!(s.progress.unwrap().done);
}

#[test]
fn click_cat_calms_after_freeze_and_reports_entered_act() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 僵住期间点击不打断。
    advance(&mut st, 0, 200, Some(Point::new(1800, 900)));
    let early = st.on_cat_click(area(), size());
    assert!(early.entered_act.is_none());
    assert_eq!(st.act(), OnboardAct::Flee);

    // 僵住结束、正在窜跳时点击立刻安抚，并落地回到地板。
    advance(&mut st, 200, 500, Some(Point::new(1800, 900)));
    let caught = st.on_cat_click(area(), size());
    assert_eq!(caught.entered_act, Some(OnboardAct::Calm));
    assert_eq!(st.act(), OnboardAct::Calm);
    advance(&mut st, 700, 400, None);
    assert_eq!(st.cur_pos().y, area().bottom() - size().y);
}

#[test]
fn pause_freezes_timers_and_24s_auto_calms_flee() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    advance(&mut st, 0, 1600, None);
    assert_eq!(st.act(), OnboardAct::Flee);
    // 锁屏暂停 20 秒，计时不应推进。
    st.set_paused(true, MonoMs(1600));
    advance(&mut st, 1600, 20_000, None);
    assert_eq!(st.act(), OnboardAct::Flee);
    st.set_paused(false, MonoMs(21_600));
    // 恢复后满 22 秒仍未到 24 秒兜底，但已跑累喘气。
    advance(&mut st, 21_600, 22_000, None);
    assert_eq!(st.act(), OnboardAct::Flee);
    assert_eq!(st.speech(), Some("呼……跑不动了……"));
    // 再过 2 秒触发 24 秒自动安抚，且无光标时默认落户右下角。
    advance(&mut st, 43_600, 2000, None);
    assert_eq!(st.act(), OnboardAct::Calm);
    assert_eq!(st.nest(), Point::new(1920 - 192, 1040 - 288));
}

#[test]
fn replay_mode_never_writes_configs_or_progress() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        true,
        "旧名字".into(),
        String::new(),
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
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 3 分钟无操作自动跳过取名。
    advance(&mut st, 0, IDLE_SKIP_MS, None);
    assert_eq!(st.speech(), Some("那……先叫我团子吧。"));
    assert!(st.ui_snapshot().hint.is_empty());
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

#[test]
fn package_waits_for_click_with_periodic_wiggle_and_opens_on_click() {
    let (mut st, start_pos) = OnboardState::new(
        OnboardAct::Package,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 下落途中点击不提前开盖。
    advance(&mut st, 0, 300, None);
    st.on_cat_click(area(), size());
    assert!(!st.visual().show_cat);
    assert_eq!(st.visual().package.as_ref().unwrap().open, 0.0);

    // 落地后进入等待点击状态，5 秒内不自动开箱，但每 1.8 秒周期轻晃。
    let mut t = 300u64;
    let mut saw_wiggle = false;
    let mut saw_still = false;
    for _ in 0..55 {
        t += 100;
        st.tick(MonoMs(t), Some(Point::new(100, 500)), area(), size(), 1.0);
        if st.package.is_waiting_click() {
            let pkg = st.visual().package.unwrap();
            assert_eq!(pkg.open, 0.0);
            assert!(!st.visual().show_cat);
            if pkg.tilt.abs() > 1.0 {
                saw_wiggle = true;
            } else {
                saw_still = true;
            }
        }
    }
    assert_eq!(st.act(), OnboardAct::Package);
    assert!(st.package.is_waiting_click());
    assert!(saw_wiggle && saw_still, "等待点击期间应周期轻晃并间歇静止");
    const { assert!(PKG_SHAKE_PERIOD_MS >= 1_500 && PKG_SHAKE_PERIOD_MS <= 2_000) };

    // 用户点击盒子：立刻弹盖，随后按 FALL_G 重力水平窜出并落地缓冲后切入 Flee。
    st.on_cat_click(area(), size());
    let floor_y = area().bottom() - size().y;
    let mut saw_open = false;
    let mut saw_dart_airborne = false;
    let mut saw_dart_dx = false;
    let mut saw_landing_dust = false;
    for _ in 0..90 {
        t += 16;
        st.tick(MonoMs(t), Some(Point::new(100, 500)), area(), size(), 1.0);
        if st.act() == OnboardAct::Flee {
            break;
        }
        if let Some(pkg) = st.visual().package
            && pkg.open > 0.5
        {
            saw_open = true;
        }
        if st.package.is_darting() {
            if st.cur_pos().y < floor_y - 10 {
                saw_dart_airborne = true;
                assert_eq!(st.pose(&Pose::default()).ground_alpha, 0.0);
            }
            if (st.cur_pos().x - start_pos.x).abs() > 200 {
                saw_dart_dx = true;
            }
            if st.pose(&Pose::default()).landing_dust > 0.2 {
                saw_landing_dust = true;
            }
        }
    }
    assert!(saw_open, "点击后应立即弹开盒盖");
    assert!(saw_dart_airborne, "窜出过程应有 FALL_G 重力抛物线腾空");
    assert!(saw_dart_dx, "窜出过程应产生真实水平位移");
    assert!(saw_landing_dust, "窜出落地应触发缓冲扬尘");
    assert_eq!(st.cur_pos().y, floor_y, "窜出结束后应精准落在地面线");
    assert_eq!(st.act(), OnboardAct::Flee);
}

#[test]
fn package_self_opens_after_15s_timeout_and_darts_with_gravity() {
    let (mut st, start_pos) = OnboardState::new(
        OnboardAct::Package,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 落地后满 14.5 秒仍处于等待状态，未提前自开。
    let before_timeout = PKG_LAND_MS + PKG_AUTO_OPEN_MS - 500;
    advance(&mut st, 0, before_timeout, None);
    assert_eq!(st.act(), OnboardAct::Package);
    assert!(st.package.is_waiting_click());
    assert!(!st.visual().show_cat);

    // 超过 15 秒兜底：猫自行顶开盒盖并按重力窜出，不卡死。
    let mut t = before_timeout;
    let mut saw_self_open = false;
    let mut saw_airborne = false;
    let mut max_dx = 0i32;
    let floor_y = area().bottom() - size().y;
    for _ in 0..160 {
        t += 16;
        st.tick(MonoMs(t), None, area(), size(), 1.0);
        if st.package.is_self_opened() {
            saw_self_open = true;
        }
        if st.package.is_darting() {
            if st.cur_pos().y < floor_y - 10 {
                saw_airborne = true;
            }
            max_dx = max_dx.max((st.cur_pos().x - start_pos.x).abs());
        }
        if st.act() == OnboardAct::Flee {
            break;
        }
    }
    assert!(saw_self_open, "15 秒无人点击应触发猫自行掀盖");
    assert!(saw_airborne, "自掀盖窜出应有重力腾空");
    assert!(
        max_dx > 200,
        "自掀盖窜出应产生真实水平位移，max_dx={max_dx}"
    );
    assert_eq!(st.cur_pos().y, floor_y);
    assert_eq!(st.act(), OnboardAct::Flee);
}

#[test]
fn nameplate_caret_blinks_every_530ms_and_resets_on_input() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 未聚焦时光标恒为 false。
    assert!(!st.visual().tag.as_ref().unwrap().caret_on);
    st.tick(MonoMs(200), None, area(), size(), 1.0);
    assert!(!st.visual().tag.as_ref().unwrap().caret_on);

    // 聚焦后立刻常亮，推进 500ms 仍亮，过 530ms 翻灭，过 1060ms 翻亮。
    st.handle_input(OnboardInput::FocusNameplate, None, area(), size());
    assert!(st.visual().tag.as_ref().unwrap().caret_on);
    st.tick(MonoMs(700), None, area(), size(), 1.0);
    assert!(st.visual().tag.as_ref().unwrap().caret_on);
    st.tick(MonoMs(740), None, area(), size(), 1.0);
    assert!(!st.visual().tag.as_ref().unwrap().caret_on);
    advance(&mut st, 740, 530, None);
    assert!(st.visual().tag.as_ref().unwrap().caret_on);

    // 灭灯期敲字应立即重置光标计时，重新常亮至少 530ms。
    advance(&mut st, 1270, 530, None);
    assert!(!st.visual().tag.as_ref().unwrap().caret_on);
    st.handle_input(
        OnboardInput::SetNameText {
            text: "小".into(),
            error_line: None,
        },
        None,
        area(),
        size(),
    );
    assert!(st.visual().tag.as_ref().unwrap().caret_on);
    advance(&mut st, 1800, 400, None);
    assert!(st.visual().tag.as_ref().unwrap().caret_on);
    advance(&mut st, 2200, 140, None);
    assert!(!st.visual().tag.as_ref().unwrap().caret_on);
}

#[test]
fn nameplate_erase_animation_preserves_punctuation_and_emits_sound_cues() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    st.handle_input(OnboardInput::FocusNameplate, None, area(), size());

    // 输入带标点的名字，whisker-core 不得过滤标点，且发出 EngraveTick。
    let add = st.handle_input(
        OnboardInput::SetNameText {
            text: "小橘·No.1!".into(),
            error_line: None,
        },
        None,
        area(),
        size(),
    );
    assert_eq!(add.sound.map(|(c, _)| c), Some(SoundCue::EngraveTick));
    assert_eq!(st.visual().tag.as_ref().unwrap().name, "小橘·No.1!");
    assert_eq!(st.visual().tag.as_ref().unwrap().engrave, 0.0);

    // 推完刻字动画后执行退格，触发 erase 动画（0.0 -> 1.0 over 160ms）并发出 EraseTick。
    st.tick(MonoMs(300), None, area(), size(), 1.0);
    assert_eq!(st.visual().tag.as_ref().unwrap().engrave, 1.0);

    let del = st.handle_input(
        OnboardInput::SetNameText {
            text: "小橘·No.1".into(),
            error_line: None,
        },
        None,
        area(),
        size(),
    );
    assert_eq!(del.sound.map(|(c, _)| c), Some(SoundCue::EraseTick));
    assert_eq!(st.visual().tag.as_ref().unwrap().name, "小橘·No.1");
    assert_eq!(st.visual().tag.as_ref().unwrap().erase, 0.0);

    st.tick(MonoMs(380), None, area(), size(), 1.0);
    let mid = st.visual().tag.unwrap();
    assert!((mid.erase - 0.5).abs() < 0.05, "erase={}", mid.erase);
    assert!(st.pose(&Pose::default()).ear_l < 4.0);

    st.tick(MonoMs(480), None, area(), size(), 1.0);
    assert_eq!(st.visual().tag.as_ref().unwrap().erase, 1.0);

    // 确认名字发出 Chime。
    let ok = st.handle_input(
        OnboardInput::ConfirmName {
            name: "小橘·No.1".into(),
        },
        None,
        area(),
        size(),
    );
    assert_eq!(ok.sound.map(|(c, _)| c), Some(SoundCue::Chime));
    assert_eq!(st.speech(), Some("小橘·No.1……是我吗？"));
    assert!(st.ui_snapshot().hint.is_empty());
}

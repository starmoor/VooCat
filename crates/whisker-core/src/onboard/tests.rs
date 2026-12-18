//! 首次开箱五幕状态机的单元测试，覆盖流程流转、追逐安抚、暂停、重播与跳过。
//! 子模块导航：重播、跳过与呼叫天线姿势测试 `flow_extra`、包裹点击自开、名牌光标与刻字擦除测试 `package_and_nameplate`。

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

    // 安抚后原地停下 -> 进入第三幕，包裹仍带寄出便签。
    let calm_x = st.cur_pos().x;
    let s = advance(&mut st, t, CALM_LOOK_MS, None);
    t += CALM_LOOK_MS;
    assert_eq!(st.act(), OnboardAct::Nameplate);
    assert_eq!(st.cur_pos(), Point::new(calm_x, floor_y));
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

mod flow_extra;
mod package_and_nameplate;

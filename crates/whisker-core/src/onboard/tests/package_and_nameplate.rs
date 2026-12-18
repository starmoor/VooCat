//! 开箱包裹点击与超时自开、名牌光标闪烁与刻字擦除音效单元测试。
//! 子模块导航：第一幕便签编辑与随机测试 `shipping_note`。

use super::*;

mod shipping_note;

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

#[test]
fn nameplate_direct_init_starts_at_box_home() {
    let expected = box_home(area(), size());
    let (st, start_pos) = OnboardState::new(
        OnboardAct::Nameplate,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    assert_eq!(start_pos, expected);
    assert_eq!(st.cur_pos(), expected);
    assert_eq!(st.move_start, expected);
}

#[test]
fn nameplate_entry_clamps_x_at_left_and_right_area_edges() {
    let floor_y = area().bottom() - size().y;
    let max_x = area().right() - size().x;

    // 1) Calm 期间工作区右边界收窄，过渡到 Nameplate 时应钳制在合法右边界。
    let (mut st, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    advance(&mut st, 0, FLEE_FREEZE_MS + 100, None);
    st.cur_pos = Point::new(max_x, floor_y);
    st.on_cat_click(area(), size());
    assert_eq!(st.act(), OnboardAct::Calm);
    let narrow = Rect::new(0, 0, 1280, 1040);
    let narrow_max_x = narrow.right() - size().x;
    st.on_layout(narrow, size());
    let mut t = FLEE_FREEZE_MS + 100;
    let mut moved = None;
    for _ in 0..20 {
        t += 100;
        let step = st.tick(MonoMs(t), None, narrow, size(), 1.0);
        if step.move_to.is_some() {
            moved = step.move_to;
        }
        if st.act() == OnboardAct::Nameplate {
            break;
        }
    }
    assert_eq!(st.act(), OnboardAct::Nameplate);
    assert_eq!(st.cur_pos(), Point::new(narrow_max_x, floor_y));
    assert_eq!(st.move_start, st.cur_pos());
    assert_eq!(moved, Some(st.cur_pos()));

    // 2) Calm 期间工作区左边界右移，过渡到 Nameplate 时应钳制在合法左边界。
    let (mut st_left, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    advance(&mut st_left, 0, FLEE_FREEZE_MS + 100, None);
    st_left.cur_pos = Point::new(0, floor_y);
    st_left.on_cat_click(area(), size());
    let shifted = Rect::new(240, 0, 1680, 1040);
    st_left.on_layout(shifted, size());
    let mut tl = FLEE_FREEZE_MS + 100;
    let mut moved_left = None;
    for _ in 0..20 {
        tl += 100;
        let step = st_left.tick(MonoMs(tl), None, shifted, size(), 1.0);
        if step.move_to.is_some() {
            moved_left = step.move_to;
        }
        if st_left.act() == OnboardAct::Nameplate {
            break;
        }
    }
    assert_eq!(st_left.act(), OnboardAct::Nameplate);
    assert_eq!(st_left.cur_pos(), Point::new(shifted.x, floor_y));
    assert_eq!(st_left.move_start, st_left.cur_pos());
    assert_eq!(moved_left, Some(st_left.cur_pos()));

    // 3) 贴近右边缘但仍在合法范围内时，应保留原 X 不回中。
    let (mut st_near, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    advance(&mut st_near, 0, FLEE_FREEZE_MS + 100, None);
    let near_edge = Point::new(max_x - 6, floor_y);
    st_near.cur_pos = near_edge;
    st_near.on_cat_click(area(), size());
    advance(&mut st_near, FLEE_FREEZE_MS + 100, CALM_LOOK_MS, None);
    assert_eq!(st_near.act(), OnboardAct::Nameplate);
    assert_eq!(st_near.cur_pos(), near_edge);
    assert_eq!(st_near.move_start, near_edge);

    // 4) JumpAct 直接切入 Nameplate 时同样钳制左右越界并落回地面。
    st_near.cur_pos = Point::new(-120, 400);
    let s_l = st_near.handle_input(
        OnboardInput::JumpAct(OnboardAct::Nameplate),
        None,
        area(),
        size(),
    );
    assert_eq!(st_near.cur_pos(), Point::new(area().x, floor_y));
    assert_eq!(st_near.move_start, st_near.cur_pos());
    assert_eq!(s_l.move_to, Some(st_near.cur_pos()));

    st_near.cur_pos = Point::new(area().right() + 120, 400);
    let s_r = st_near.handle_input(
        OnboardInput::JumpAct(OnboardAct::Nameplate),
        None,
        area(),
        size(),
    );
    assert_eq!(st_near.cur_pos(), Point::new(max_x, floor_y));
    assert_eq!(st_near.move_start, st_near.cur_pos());
    assert_eq!(s_r.move_to, Some(st_near.cur_pos()));
}

//! 开箱包裹点击与超时自开、名牌光标闪烁与刻字擦除音效单元测试。
//! 子模块导航：第一幕便签编辑与随机测试 `shipping_note`、名牌擦除与边缘钳制测试 `nameplate`。

use super::*;

mod nameplate;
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
fn package_never_auto_opens_without_user_action_and_opens_on_note_confirm() {
    let (mut st, start_pos) = OnboardState::new(
        OnboardAct::Package,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 落地后即便超过 30 秒无人操作，也绝不自动拆箱，持续保持等待与未显示小猫。
    let wait_long = PKG_LAND_MS + 30_000;
    advance(&mut st, 0, wait_long, None);
    assert_eq!(st.act(), OnboardAct::Package);
    assert!(st.package.is_waiting_click());
    assert!(!st.visual().show_cat);
    assert_eq!(st.visual().package.as_ref().unwrap().open, 0.0);

    // 点击便签「确认」：立刻开盖并按重力窜出切入 Flee。
    st.handle_input(OnboardInput::ConfirmNote, None, area(), size());
    let mut t = wait_long;
    let mut saw_open = false;
    let mut saw_airborne = false;
    let mut max_dx = 0i32;
    let floor_y = area().bottom() - size().y;
    for _ in 0..160 {
        t += 16;
        st.tick(MonoMs(t), None, area(), size(), 1.0);
        if let Some(pkg) = st.visual().package
            && pkg.open > 0.5
        {
            saw_open = true;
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
    assert!(saw_open, "点击便签确认应立即开盖");
    assert!(saw_airborne, "开盖窜出应有重力腾空");
    assert!(max_dx > 200, "开盖窜出应产生真实水平位移，max_dx={max_dx}");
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

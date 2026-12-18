//! 名牌刻字擦除动画音效、直入定位与工作区左右边缘钳制回归测试。

use super::super::*;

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

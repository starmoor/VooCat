//! 开箱包裹点击与超时自开、名牌光标闪烁与刻字擦除音效单元测试。

use super::*;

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

fn new_state(act: OnboardAct, replay: bool, note: &str) -> OnboardState {
    OnboardState::new(
        act,
        replay,
        String::new(),
        note.into(),
        area(),
        size(),
        MonoMs(0),
    )
    .0
}

fn send_input(st: &mut OnboardState, input: OnboardInput) -> OnboardStep {
    st.handle_input(input, None, area(), size())
}

#[test]
fn note_shuffle_is_deterministic_avoids_repeat_and_skips_replay_sync() {
    use crate::stats::Breed;
    let (mut a, mut b) = (
        new_state(OnboardAct::Package, false, "橘猫\n1岁"),
        new_state(OnboardAct::Package, false, "橘猫\n1岁"),
    );
    let sa1 = send_input(&mut a, OnboardInput::ShuffleNote { seed: 42 });
    let sb1 = send_input(&mut b, OnboardInput::ShuffleNote { seed: 42 });
    let m1 = sa1.note_meta.expect("首次开箱换一张应回传品种与月龄");
    assert_eq!(sa1.note_meta, sb1.note_meta);
    assert_eq!(sa1.sound, Some((SoundCue::BoxRustle, 0.55)));
    assert_eq!(
        a.shipping_note(),
        format_shipping_note(m1.breed, m1.age_months)
    );
    assert_eq!(a.shipping_note(), b.shipping_note());
    assert_ne!(a.shipping_note(), "橘猫\n1岁");

    // 同一 seed 连点「换一张」会确定性顺延到不同便签，避免界面无变化。
    let prev = a.shipping_note().to_string();
    let sa2 = send_input(&mut a, OnboardInput::ShuffleNote { seed: 42 });
    let sb2 = send_input(&mut b, OnboardInput::ShuffleNote { seed: 42 });
    assert_eq!(sa2.note_meta, sb2.note_meta);
    assert_ne!(a.shipping_note(), prev);

    // 重播模式仅更新箱面便签展示与音效，不回传 note_meta 覆盖既有资料。
    let mut rep = new_state(OnboardAct::Package, true, "橘猫\n1岁");
    let rs = send_input(
        &mut rep,
        OnboardInput::SetNoteMeta {
            breed: Breed::Calico,
            age_months: 18.0,
        },
    );
    assert!(rs.note_meta.is_none());
    assert_eq!(rs.sound, Some((SoundCue::BoxRustle, 0.55)));
    assert_eq!(rep.shipping_note(), "三花猫\n1岁半");
    let rr = send_input(&mut rep, OnboardInput::ShuffleNote { seed: 7 });
    assert!(rr.note_meta.is_none());
    assert_ne!(rep.shipping_note(), "三花猫\n1岁半");
}

#[test]
fn note_manual_edit_clamps_invalid_and_out_of_range_age() {
    use crate::stats::{Breed, DEFAULT_AGE_MONTHS, MAX_AGE_MONTHS, MIN_AGE_MONTHS};
    let mut st = new_state(OnboardAct::Package, false, "");
    advance(&mut st, 0, PKG_LAND_MS + 100, None);
    let cases = [
        (Breed::CowCat, f32::NAN, DEFAULT_AGE_MONTHS, "奶牛猫\n1岁"),
        (
            Breed::CowCat,
            f32::INFINITY,
            DEFAULT_AGE_MONTHS,
            "奶牛猫\n1岁",
        ),
        (
            Breed::CowCat,
            f32::NEG_INFINITY,
            DEFAULT_AGE_MONTHS,
            "奶牛猫\n1岁",
        ),
        (Breed::Ragdoll, -5.0, MIN_AGE_MONTHS, "布偶猫\n2个月"),
        (Breed::BritishShorthair, 999.0, MAX_AGE_MONTHS, "英短\n30岁"),
        (Breed::Calico, 18.0, 18.0, "三花猫\n1岁半"),
    ];
    for (breed, age_months, want_age, want_note) in cases {
        let s = send_input(&mut st, OnboardInput::SetNoteMeta { breed, age_months });
        assert_eq!(
            s.note_meta,
            Some(OnboardNoteMeta {
                breed,
                age_months: want_age
            })
        );
        assert_eq!(
            st.visual().package.unwrap().note.as_deref(),
            Some(want_note)
        );
    }
}

#[test]
fn note_edit_wiggles_package_without_resetting_15s_auto_open() {
    use crate::{onboard::package::PKG_NOTE_WIGGLE_MS, stats::Breed};
    let mut st = new_state(OnboardAct::Package, false, "");
    // 下落空中切换便签也会轻晃，但不产生悬空扬尘。
    st.tick(MonoMs(100), None, area(), size(), 1.0);
    send_input(
        &mut st,
        OnboardInput::SetNoteMeta {
            breed: Breed::DragonLi,
            age_months: 6.0,
        },
    );
    st.tick(MonoMs(170), None, area(), size(), 1.0);
    let drop_pkg = st.visual().package.unwrap();
    assert!(drop_pkg.tilt.abs() > 1.0, "下落期切换便签应触发轻晃");
    assert_eq!(drop_pkg.dust, 0.0, "未落地前不应产生扬尘");

    // 等待点击静默窗口内（900ms % 1800 >= 520）切换便签：触发轻晃并在结束后归零。
    let quiet_t = PKG_LAND_MS + 900;
    advance(&mut st, 170, quiet_t - 170, None);
    assert!(st.package.is_waiting_click());
    assert_eq!(st.visual().package.unwrap().tilt, 0.0);
    send_input(&mut st, OnboardInput::ShuffleNote { seed: 11 });
    st.tick(MonoMs(quiet_t + 70), None, area(), size(), 1.0);
    assert!(
        st.visual().package.unwrap().tilt.abs() > 1.0,
        "静默期应触发轻晃"
    );
    let after_wiggle = quiet_t + PKG_NOTE_WIGGLE_MS + 20;
    st.tick(MonoMs(after_wiggle), None, area(), size(), 1.0);
    assert_eq!(st.visual().package.unwrap().tilt, 0.0);

    // 接近 15 秒超时前反复切换便签，仍须按原 15 秒准时自掀盖。
    let near = PKG_LAND_MS + PKG_AUTO_OPEN_MS - 300;
    advance(&mut st, after_wiggle, near - after_wiggle, None);
    assert!(st.package.is_waiting_click());
    for seed in 20..25 {
        send_input(&mut st, OnboardInput::ShuffleNote { seed });
        send_input(
            &mut st,
            OnboardInput::SetNoteMeta {
                breed: Breed::AmericanShorthair,
                age_months: 10.0,
            },
        );
    }
    advance(&mut st, near, 200, None);
    assert!(st.package.is_waiting_click());
    advance(&mut st, near + 200, 100, None);
    assert!(
        st.package.is_self_opened(),
        "切换便签不得重置 15 秒自掀盖计时"
    );
}

#[test]
fn note_edits_ignored_outside_package_dropping_and_waiting() {
    use crate::stats::Breed;
    let check = |st: &mut OnboardState, expected: &str| {
        let s1 = send_input(st, OnboardInput::ShuffleNote { seed: 5 });
        let s2 = send_input(
            st,
            OnboardInput::SetNoteMeta {
                breed: Breed::Siamese,
                age_months: 9.0,
            },
        );
        assert!(s1.note_meta.is_none() && s1.sound.is_none());
        assert!(s2.note_meta.is_none() && s2.sound.is_none());
        assert_eq!(st.shipping_note(), expected);
    };

    // 第一幕 Opening 与 Darting 阶段忽略编辑。
    let mut st = new_state(OnboardAct::Package, false, "橘猫\n1岁");
    advance(&mut st, 0, PKG_LAND_MS + 100, None);
    st.on_cat_click(area(), size());
    check(&mut st, "橘猫\n1岁");
    advance(&mut st, PKG_LAND_MS + 100, 500, None);
    assert!(st.package.is_darting());
    check(&mut st, "橘猫\n1岁");

    // 其余各幕均忽略便签编辑。
    for act in [
        OnboardAct::Flee,
        OnboardAct::Calm,
        OnboardAct::Nameplate,
        OnboardAct::Call,
        OnboardAct::Settle,
    ] {
        let mut other = new_state(act, false, "狸花猫\n2岁");
        check(&mut other, "狸花猫\n2岁");
    }
}

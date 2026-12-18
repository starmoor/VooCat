//! 开箱第一幕猫星寄出便签的手动编辑、随机换一张与越界夹紧单元测试。

use super::super::*;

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

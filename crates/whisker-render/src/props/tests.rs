//! 开箱道具画法的单元测试，覆盖包裹、寄出便签、铭牌、天线星芒与信号波纹。

use super::*;
use crate::frame::Frame;

fn frame_at(scale: f32, draw: impl FnOnce(&mut Canvas)) -> Frame {
    let mut cv = Canvas::new(192, 192, scale).unwrap();
    draw(&mut cv);
    cv.into_frame()
}

fn package_frame(package: Package) -> Frame {
    let look = Look::orange();
    frame_at(1.0, |cv| {
        draw_package(cv, &look, package, None, None, (0.0, 0.0)).unwrap()
    })
}

fn tag_frame(name: &str, font: Option<&Font>) -> Frame {
    let look = Look::orange();
    frame_at(1.0, |cv| {
        draw_tag(cv, &look, Tag::default(), name, font, (96.0, 96.0)).unwrap()
    })
}

#[test]
fn out_of_range_package_params_are_tidied() {
    let p = Package {
        lift: f32::NAN,
        squash: f32::INFINITY,
        tilt: f32::NEG_INFINITY,
        open: 2.0,
        dust: -1.0,
    }
    .tidied();
    // 不是有限数的一律回到默认值，越界的才夹到边上。
    assert_eq!(
        p,
        Package {
            lift: 0.0,
            squash: 1.0,
            tilt: 0.0,
            open: 1.0,
            dust: 0.0
        }
    );
}

#[test]
fn the_package_sits_on_the_ground_and_takes_it_along() {
    let ground = GROUND as i32;
    let (_, _, _, bottom) = package_frame(Package::default()).opaque_bounds().unwrap();
    // 描边压在轮廓上，有一半在箱子外面。
    assert!((bottom - ground).abs() <= 2, "箱底在 {bottom}");
    let lifted = package_frame(Package {
        lift: 40.0,
        ..Package::default()
    });
    let (_, _, _, bottom) = lifted.opaque_bounds().unwrap();
    assert!(
        (bottom - (ground - 40)).abs() <= 2,
        "抬起来之后箱底在 {bottom}"
    );
}

#[test]
fn the_lid_opens_upward_and_stays_in_frame() {
    let (_, t, _, _) = package_frame(Package::default()).opaque_bounds().unwrap();
    let (ol, ot, or, ob) = package_frame(Package {
        open: 1.0,
        ..Package::default()
    })
    .opaque_bounds()
    .unwrap();
    // 盖子往上掀，整体变高；两半略往外斜，但都在画布里。
    assert!(ot < t - 20, "合着顶在 {t}，开盖后顶在 {ot}");
    assert!(ol >= 0 && or <= 192 && ot >= 0, "{ol}..{or}，顶在 {ot}");
    assert!(ob <= GROUND as i32 + 2, "底在 {ob}");
}

#[test]
fn a_package_full_of_nan_still_draws() {
    let wild = Package {
        lift: f32::NAN,
        squash: f32::NAN,
        tilt: f32::NAN,
        open: f32::NAN,
        dust: f32::NAN,
    };
    assert_eq!(wild.tidied(), Package::default());
    assert!(package_frame(wild).opaque_bounds().is_some());
}

#[test]
fn a_blank_tag_is_a_plate_with_a_groove() {
    let (l, t, r, b) = tag_frame("", None).opaque_bounds().unwrap();
    // 鱼尾在左，项圈在右，牌心落在画布正中。
    assert!(
        (l - (96 - 93)).abs() <= 1 && (r - (96 + 93)).abs() <= 1,
        "{l}..{r}"
    );
    assert!(t >= 96 - 30 && b <= 96 + 30, "{t}..{b}");
}

#[test]
fn words_are_engraved_inside_the_plate() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let blank = tag_frame("", Some(&font));
    let named = tag_frame("一二三四五六七八", Some(&font));
    let (l, t, r, b) = blank.opaque_bounds().unwrap();
    let (nl, nt, nr, nb) = named.opaque_bounds().unwrap();
    // 八个字刻满也不伸出牌子。
    assert!(
        nl >= l && nt >= t && nr <= r && nb <= b,
        "{nl},{nt},{nr},{nb} 对 {l},{t},{r},{b}"
    );
    assert_ne!(named.rgba, blank.rgba, "刻了字的牌子和空牌子总得不一样");
}

#[test]
fn the_last_word_lands_big_then_settles() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let look = Look::orange();
    let settled = tag_frame("团子", Some(&font));
    let landing = frame_at(1.0, |cv| {
        draw_tag(
            cv,
            &look,
            Tag {
                engrave: 0.5,
                tilt: 0.0,
                ..Tag::default()
            },
            "团子",
            Some(&font),
            (96.0, 96.0),
        )
        .unwrap()
    });
    // 字还没落定、碎屑还在飞，画面和刻好的不一样。
    assert_ne!(landing.rgba, settled.rgba);
}

#[test]
fn waves_rise_above_their_source_and_stay_in_frame() {
    for signal in [0.0, 0.49, 0.5, 1.0] {
        for phase in [0.0, 0.33, 0.66, f32::NAN] {
            let frame = frame_at(1.0, |cv| {
                draw_waves(cv, (96.0, GROUND), phase, signal).unwrap()
            });
            let (l, t, r, b) = frame.opaque_bounds().unwrap();
            assert!(
                t < GROUND as i32 - 30,
                "phase {phase} signal {signal} 顶在 {t}"
            );
            assert!(l >= 0 && r <= 192, "phase {phase} signal {signal} {l}..{r}");
            assert!(
                b <= GROUND as i32 + 6,
                "phase {phase} signal {signal} 底在 {b}"
            );
        }
    }
}

#[test]
fn antenna_star_draws_across_signal_states() {
    let look = Look::orange();
    let idle = frame_at(1.0, |cv| {
        draw_antenna_star(cv, &look, (96.0, 96.0), 0.25, 0.0, false).unwrap()
    });
    let active = frame_at(1.0, |cv| {
        draw_antenna_star(cv, &look, (96.0, 96.0), 0.25, 1.0, true).unwrap()
    });
    assert!(idle.opaque_bounds().is_some());
    assert!(active.opaque_bounds().is_some());
    assert_ne!(idle.rgba, active.rgba);
}

/// 每个道具的落点沾上 NaN 或无穷时，回到原点照画，画布里总有东西。
#[test]
fn an_unfinite_position_falls_back_to_the_origin() {
    let look = Look::orange();
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    for frame in [
        frame_at(1.0, |cv| {
            draw_package(cv, &look, Package::default(), None, None, (nan, inf)).unwrap()
        }),
        frame_at(1.0, |cv| {
            draw_tag(cv, &look, Tag::default(), "", None, (nan, 96.0)).unwrap()
        }),
        frame_at(1.0, |cv| {
            draw_antenna_star(cv, &look, (nan, inf), nan, 1.0, true).unwrap()
        }),
        frame_at(1.0, |cv| draw_waves(cv, (nan, 150.0), 0.0, 1.0).unwrap()),
    ] {
        assert!(frame.opaque_bounds().is_some());
    }
}

#[test]
fn tag_erase_shavings_and_dimmed_state_produce_distinct_frames() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let look = Look::orange();
    let settled = tag_frame("团子", Some(&font));
    let erasing = frame_at(1.0, |cv| {
        draw_tag(
            cv,
            &look,
            Tag {
                erase: 0.35,
                ..Tag::default()
            },
            "团",
            Some(&font),
            (96.0, 96.0),
        )
        .unwrap()
    });
    let dimmed = frame_at(1.0, |cv| {
        draw_tag(
            cv,
            &look,
            Tag {
                dimmed: true,
                ..Tag::default()
            },
            "团子",
            Some(&font),
            (96.0, 96.0),
        )
        .unwrap()
    });
    assert_ne!(erasing.rgba, settled.rgba, "退格金属屑特效帧应与静止帧不同");
    assert_ne!(dimmed.rgba, settled.rgba, "未聚焦压暗态应与聚焦态不同");
    assert!(erasing.opaque_bounds().is_some());
    assert!(dimmed.opaque_bounds().is_some());
}

#[test]
fn onboard_act3_background_box_stays_unclipped_inside_canvas() {
    let look = Look::orange();
    let pkg = whisker_core::onboard::PackageVisual {
        lift: 0.0,
        squash: 1.0,
        tilt: 0.0,
        open: 1.0,
        dust: 0.0,
        offset_x: -36.0,
        show_label: true,
        in_front_of_cat: false,
        note: None,
    };
    let mut cv = Canvas::new(192, 288, 1.0).unwrap();
    let open_half_w = (69.0 + 21.0 * pkg.open) * 0.80;
    let cx = (96.0 + pkg.offset_x).clamp(open_half_w + 3.0, 192.0 - open_half_w - 3.0);
    draw_package_scaled(
        &mut cv,
        &look,
        Package {
            open: 1.0,
            ..Package::default()
        },
        None,
        None,
        (cx - 96.0, 96.0),
        0.80,
    )
    .unwrap();
    let (l, t, r, b) = cv.into_frame().opaque_bounds().unwrap();
    assert!(l >= 1 && r <= 191, "第三幕背景纸箱左右越界：{l}..{r}");
    assert!(t >= 0 && b <= 288, "第三幕背景纸箱上下越界：{t}..{b}");
}

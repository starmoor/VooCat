//! 道具非有限坐标回退、铭牌退格/压暗态与第三幕背景纸箱边界单元测试。

use super::super::*;
use super::{frame_at, tag_frame};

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

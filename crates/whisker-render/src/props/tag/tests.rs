//! 鱼形铭牌光标闪动、凹槽定位与混合字符边界单元测试。

use super::*;

fn render_tag(tag: Tag, name: &str, font: Option<&Font>) -> crate::frame::Frame {
    let mut cv = Canvas::new(192, 192, 1.0).unwrap();
    let look = Look::orange();
    draw_tag(&mut cv, &look, tag, name, font, (96.0, 96.0)).unwrap();
    cv.into_frame()
}

#[test]
fn caret_sits_strictly_above_baseline_groove_and_blinks_when_empty_or_named() {
    const { assert!(CARET_BOT_Y < GROOVE_Y - 1.5) };
    // 空名时光标闪烁应产生可见差异
    let empty_on = render_tag(
        Tag {
            caret_on: true,
            ..Tag::default()
        },
        "",
        None,
    );
    let empty_off = render_tag(
        Tag {
            caret_on: false,
            ..Tag::default()
        },
        "",
        None,
    );
    assert_ne!(
        empty_on.rgba, empty_off.rgba,
        "空名时光标应随 caret_on 闪动"
    );

    let Ok(font) = Font::load_system() else {
        return;
    };
    // 有字时光标仍应在末尾持续闪动
    let named_on = render_tag(
        Tag {
            caret_on: true,
            ..Tag::default()
        },
        "团子",
        Some(&font),
    );
    let named_off = render_tag(
        Tag {
            caret_on: false,
            ..Tag::default()
        },
        "团子",
        Some(&font),
    );
    assert_ne!(named_on.rgba, named_off.rgba, "有字时光标应尾随字符闪动");
}

#[test]
fn punctuation_and_mixed_names_stay_inside_plate_bounds() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let blank = render_tag(
        Tag {
            caret_on: false,
            ..Tag::default()
        },
        "",
        None,
    );
    let (l, t, r, b) = blank.opaque_bounds().unwrap();
    for sample in ["团·子-!?", "小橘_01。", "Cat,喵~", "一二三四五六七八"] {
        let f = render_tag(Tag::default(), sample, Some(&font));
        let (nl, nt, nr, nb) = f.opaque_bounds().unwrap();
        assert!(
            nl >= l && nt >= t && nr <= r && nb <= b,
            "{sample} 越界：({nl},{nt},{nr},{nb}) vs ({l},{t},{r},{b})"
        );
        assert_ne!(f.rgba, blank.rgba, "{sample} 应清晰刻在铭牌上");
    }
}

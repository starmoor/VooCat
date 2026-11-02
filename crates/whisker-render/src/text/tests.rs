//! 文字排版、折行与栅格化边界的单元测试。

use super::*;

#[test]
fn where_text_lands_does_not_depend_on_its_size() {
    // 回归：落位曾经多乘了一次字号，所有气泡里的字都飞出了气泡。
    let Ok(font) = Font::load_system() else {
        return;
    };
    let small = layout(&font, 6.0, "喵", 200.0);
    let big = layout(&font, 24.0, "喵", 200.0);
    let left = |laid: &Layout| {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        draw(&mut cv, &font, laid, (40.0, 100.0), Color::BLACK);
        let (l, _, r, _) = cv.into_frame().opaque_bounds().unwrap();
        (l, r)
    };
    // 同一个落位，字号只管字有多大。小字离左边近一点，大字的身位宽一点，左边界都在 40 附近。
    let (sl, sr) = left(&small);
    let (bl, br) = left(&big);
    assert!((sl - 40).abs() <= 3 && (bl - 40).abs() <= 3, "{sl} {bl}");
    assert!(br - bl > (sr - sl) * 2, "小 {sl}..{sr} 大 {bl}..{br}");
}

#[test]
fn transformed_text_follows_its_transform() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let laid = layout(&font, 14.0, "喵星寄", 200.0);
    let bounds = |t: Transform| {
        let mut cv = Canvas::new(192, 192, 2.0).unwrap();
        draw_t(&mut cv, &font, &laid, (40.0, 60.0), Color::BLACK, t);
        cv.into_frame().opaque_bounds().unwrap()
    };
    let plain = bounds(Transform::identity());
    let moved = bounds(Transform::from_translate(9.0, 5.0));
    // 平移的是逻辑坐标，画布放大两倍，像素上就是 18 和 10。
    assert!(
        (moved.0 - plain.0 - 18).abs() <= 1 && (moved.1 - plain.1 - 10).abs() <= 1,
        "{plain:?} {moved:?}"
    );
    let zoomed = bounds(Transform::from_scale(2.0, 2.0));
    // 绕原点放大两倍，离原点越远挪得越多，所以每个边界都是原来的两倍。
    assert!(
        (zoomed.0 - plain.0 * 2).abs() <= 2 && (zoomed.1 - plain.1 * 2).abs() <= 2,
        "{plain:?} {zoomed:?}"
    );
}

/// 改成逐字形之前的 `draw`，原样留着当对照。
fn draw_before_the_split(
    cv: &mut Canvas,
    font: &Font,
    layout: &Layout,
    origin: (f32, f32),
    color: Color,
) {
    let s = cv.scale();
    let scale = PxScale {
        x: layout.size * s,
        y: layout.size * s,
    };
    let face = font.font();
    let scaled = face.as_scaled(scale);
    let mut baseline = (origin.1 + layout.ascent) * s;
    for line in &layout.lines {
        let mut x = origin.0 * s;
        for ch in line.chars() {
            let id = scaled.font.glyph_id(ch);
            if let Some(glyph) = scaled.font.outline_glyph(ab_glyph::Glyph {
                id,
                scale,
                position: ab_glyph::point(x, baseline),
            }) {
                let bounds = glyph.px_bounds();
                let width = bounds.width().ceil().max(0.0) as u32;
                let height = bounds.height().ceil().max(0.0) as u32;
                let mut coverage = vec![0.0; (width * height) as usize];
                glyph.draw(|gx, gy, c| {
                    if let Some(slot) = coverage.get_mut(gy as usize * width as usize + gx as usize)
                    {
                        *slot = c;
                    }
                });
                cv.paint_coverage(
                    bounds.min.x.floor() as i32,
                    bounds.min.y.floor() as i32,
                    width,
                    height,
                    &coverage,
                    color,
                );
            }
            x += scaled.h_advance(id);
        }
        baseline += layout.line_height * s;
    }
}

#[test]
fn draw_is_pixel_identical_to_before_the_split() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    for (size, text, max_width) in [
        (14.0, "喵星寄", 200.0),
        (11.0, "今天天气不错，我们去公园吧。", 64.0),
        (11.0, "hello  world\n second line ", 50.0),
        (9.0, " ", 50.0),
    ] {
        let laid = layout(&font, size, text, max_width);
        for (canvas_scale, origin, color) in [
            (1.0, (40.0, 100.0), Color::BLACK),
            (2.0, (12.3, 7.8), Color::from_rgba8(255, 240, 210, 200)),
            (1.5, (-6.0, 60.0), Color::from_rgba8(122, 78, 18, 255)),
        ] {
            let render = |f: fn(&mut Canvas, &Font, &Layout, (f32, f32), Color)| {
                let mut cv = Canvas::new(192, 192, canvas_scale).unwrap();
                f(&mut cv, &font, &laid, origin, color);
                cv.into_frame().rgba
            };
            assert_eq!(
                render(draw),
                render(draw_before_the_split),
                "{text} {canvas_scale}"
            );
        }
    }
}

#[test]
fn a_transform_that_is_not_finite_draws_nothing_and_does_not_panic() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let laid = layout(&font, 14.0, "喵", 200.0);
    let mut cv = Canvas::new(64, 64, 2.0).unwrap();
    draw_t(
        &mut cv,
        &font,
        &laid,
        (10.0, 10.0),
        Color::BLACK,
        Transform::from_translate(f32::NAN, f32::INFINITY),
    );
    assert!(cv.into_frame().opaque_bounds().is_none());
}

#[test]
fn layout_normalizes_non_finite_max_width_and_caps_size() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    for bad_size in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -12.0] {
        let empty = layout(&font, bad_size, "喵", 100.0);
        assert!(empty.lines.is_empty());
        assert_eq!(empty.width, 0.0);
        assert_eq!(empty.height, 0.0);
        assert_eq!(empty.size, 0.0);
    }

    let huge = layout(&font, 1e5, "喵", 1e6);
    assert_eq!(huge.size, MAX_FONT_SIZE);
    assert!(huge.width.is_finite() && huge.width > 0.0);
    assert!(huge.height.is_finite() && huge.height > 0.0);

    for mw in [f32::NAN, -f32::NAN, f32::INFINITY] {
        let laid = layout(&font, 14.0, "今天天气不错", mw);
        assert_eq!(laid.lines, vec!["今天天气不错"]);
        assert!(
            laid.width.is_finite() && laid.width > 0.0,
            "mw={mw} 不应不换行却返回 width={}",
            laid.width
        );
    }

    for mw in [f32::NEG_INFINITY, -20.0, 0.0] {
        let laid = layout(&font, 14.0, "喵星", mw);
        assert_eq!(laid.lines, vec!["喵", "星"]);
        assert_eq!(laid.width, 0.0);
    }
}

#[test]
fn glyph_raster_rejects_non_finite_origin_and_huge_forged_layout() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let laid = layout(&font, 14.0, "喵", 200.0);
    for origin in [
        (f32::NAN, 10.0),
        (10.0, f32::INFINITY),
        (f32::NEG_INFINITY, 0.0),
    ] {
        let mut cv = Canvas::new(64, 64, 1.0).unwrap();
        draw_weighted(&mut cv, &font, &laid, origin, Color::BLACK, 0.5);
        assert!(cv.into_frame().opaque_bounds().is_none());
    }

    let mut emitted = 0usize;
    for bad_scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -2.0] {
        for_each_glyph(&font, &laid, (10.0, 10.0), bad_scale, |_, _, _, _, _| {
            emitted += 1;
        });
    }
    let bad_metrics = Layout {
        ascent: f32::NAN,
        ..laid.clone()
    };
    for_each_glyph(&font, &bad_metrics, (10.0, 10.0), 1.0, |_, _, _, _, _| {
        emitted += 1;
    });
    assert_eq!(emitted, 0);

    // 伪造极大字号与缩放：被上限拦截后不应发生 OOM 或 panic。
    let forged = Layout {
        lines: vec!["喵".to_string()],
        width: 1e6,
        height: 1e6,
        size: 1e6,
        line_height: 1e6,
        ascent: 1e6,
    };
    for_each_glyph(&font, &forged, (0.0, 0.0), 1e5, |_, _, w, h, cov| {
        assert!(w <= MAX_GLYPH_DIM && h <= MAX_GLYPH_DIM);
        assert!(cov.len() <= MAX_GLYPH_PIXELS);
    });
}

/// 测试环境不一定有中文字体，排版逻辑用假字宽验证。
fn fake_layout(text: &str, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        wrap_paragraph(
            paragraph,
            max_width,
            |c| if c == ' ' { 3.0 } else { 10.0 },
            &mut lines,
        );
    }
    lines
}

#[test]
fn cjk_breaks_anywhere_except_before_punctuation() {
    assert_eq!(
        fake_layout("今天天气不错我们去公园吧", 60.0),
        vec!["今天天气不错", "我们去公园吧"]
    );
    // 句号不能打头，所以“吧”被一起带到下一行。
    assert_eq!(
        fake_layout("今天天气不错我们去公园吧。", 60.0),
        vec!["今天天气不错", "我们去公园", "吧。"]
    );
}

#[test]
fn latin_breaks_at_spaces() {
    assert_eq!(
        fake_layout("hello world foo", 95.0),
        vec!["hello", "world foo"]
    );
    // 放不下一个词时才硬切。
    assert_eq!(fake_layout("hello world", 50.0), vec!["hello", "world"]);
    // 没有空格的长词硬切。
    assert_eq!(
        fake_layout("abcdefghij", 30.0),
        vec!["abc", "def", "ghi", "j"]
    );
    // 连着几个空格时断在最后一个后面，行尾一个都不留。
    assert_eq!(fake_layout("ab   cd", 20.0), vec!["ab", "cd"]);
}

#[test]
fn explicit_newlines_and_empty() {
    assert_eq!(fake_layout("a\n\nb", 100.0), vec!["a", "", "b"]);
    // 只有空格的段落与空段落一样算空行；`\r\n` 不留痕。
    assert_eq!(fake_layout("a\n   \nb", 100.0), vec!["a", "", "b"]);
    assert_eq!(fake_layout("a\r\nb", 100.0), vec!["a", "b"]);
}

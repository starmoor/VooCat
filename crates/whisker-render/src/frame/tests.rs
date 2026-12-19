//! Frame 单元测试：BGRA 交换、命中测试、包围盒、裁切诊断与预乘 PNG 往返编码。

use super::*;

#[test]
fn bgra_swaps_red_and_blue() {
    let f = Frame {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 4],
    };
    let mut dst = [0u8; 4];
    assert_eq!(f.copy_as_bgra(&mut dst), 4);
    assert_eq!(dst, [3, 2, 1, 4]);
}

#[test]
fn short_dst_copies_whole_pixels_and_reports_it() {
    let f = Frame {
        width: 2,
        height: 1,
        rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
    };
    // 放不下一个半像素：只写第一个，返回值是真正写了的字节数。
    let mut dst = [0u8; 6];
    assert_eq!(f.copy_as_bgra(&mut dst), 4);
    assert_eq!(dst, [3, 2, 1, 4, 0, 0]);
    // 比帧长时多出来的不动。
    let mut long = [9u8; 12];
    assert_eq!(f.copy_as_bgra(&mut long), 8);
    assert_eq!(long, [3, 2, 1, 4, 7, 6, 5, 8, 9, 9, 9, 9]);
}

#[test]
fn hit_test_respects_bounds_and_alpha() {
    let mut f = Frame::empty(2, 1);
    f.rgba[3] = 200;
    f.rgba[7] = 10;
    assert!(f.is_opaque_at(0, 0));
    assert!(!f.is_opaque_at(1, 0));
    assert!(!f.is_opaque_at(2, 0));
    assert!(!f.is_opaque_at(-1, 0));
}

#[test]
fn opaque_bounds_skips_faint_pixels() {
    let mut f = Frame::empty(4, 3);
    f.rgba[(4 + 2) * 4 + 3] = 255;
    f.rgba[(2 * 4 + 3) * 4 + 3] = 255;
    f.rgba[3] = 20;
    assert_eq!(f.opaque_bounds(), Some((2, 1, 3, 2)));
    assert_eq!(Frame::empty(3, 3).opaque_bounds(), None);
    // 外部构造的短缓冲不能触发越界 panic。
    let short = Frame {
        width: 4,
        height: 4,
        rgba: vec![0, 0, 0, 255],
    };
    assert_eq!(short.pixel(0, 0), Some([0, 0, 0, 255]));
    assert_eq!(short.pixel(3, 3), None);
    assert_eq!(short.opaque_bounds(), Some((0, 0, 0, 0)));
}

#[test]
fn diagnostics_handles_empty_zero_and_padded_frames() {
    let zero = Frame::empty(0, 0).diagnostics();
    assert!(zero.empty && !zero.is_clipped && zero.opaque_bounds.is_none());
    assert_eq!(
        (zero.opaque_pixels, zero.total_pixels, zero.fill_ratio),
        (0, 0, 0.0)
    );

    let mut faint = Frame::empty(4, 4);
    faint.rgba[3] = HIT_ALPHA_THRESHOLD - 1;
    let fd = faint.diagnostics();
    assert!(fd.empty && fd.margins.is_none() && fd.clipped == [false; 4]);
    assert_eq!(fd.total_pixels, 16);

    let mut padded = Frame::empty(5, 4);
    for y in 1..=2 {
        for x in 1..=3 {
            padded.rgba[(y * 5 + x) * 4 + 3] = HIT_ALPHA_THRESHOLD;
        }
    }
    let pd = padded.diagnostics();
    assert!(!pd.empty && !pd.is_clipped && pd.clipped == [false; 4]);
    assert_eq!(pd.opaque_bounds, Some([1, 1, 3, 2]));
    assert_eq!(pd.margins, Some([1, 1, 1, 1]));
    assert_eq!((pd.opaque_pixels, pd.total_pixels), (6, 20));
    assert!((pd.fill_ratio - 0.3).abs() < 1e-12);
}

#[test]
fn diagnostics_flags_clipped_edges_and_short_buffer() {
    let mut edge = Frame::empty(4, 3);
    edge.rgba[3] = 255;
    edge.rgba[(2 * 4 + 2) * 4 + 3] = 255;
    let ed = edge.diagnostics();
    assert_eq!(ed.opaque_bounds, Some([0, 0, 2, 2]));
    assert_eq!(ed.margins, Some([0, 0, 1, 0]));
    assert_eq!(ed.clipped, [true, true, false, true]);
    assert!(ed.is_clipped);

    let short = Frame {
        width: 3,
        height: 2,
        rgba: vec![0, 0, 0, 255],
    };
    let sd = short.diagnostics();
    assert_eq!(sd.opaque_bounds, Some([0, 0, 0, 0]));
    assert_eq!(sd.opaque_pixels, 1);
    assert_eq!(sd.total_pixels, 6);
}

#[test]
fn encode_png_does_not_double_demultiply_translucent_pixels() {
    // 对应普通 alpha (20, 24, 30, 61) 与 (200, 184, 162, 116) 的预乘字节。
    let frame = Frame {
        width: 2,
        height: 1,
        rgba: vec![5, 6, 7, 61, 91, 84, 74, 116],
    };
    let png = frame.encode_png().expect("编码半透明帧失败");
    let decoded = tiny_skia::Pixmap::decode_png(&png).expect("解码 PNG 失败");
    for (got, want) in decoded.data().iter().zip(&frame.rgba) {
        assert!(
            got.abs_diff(*want) <= 1,
            "预乘往返漂移：got={got}, want={want}"
        );
    }
    let straight = decoded.take_demultiplied();
    let expected_straight = [20u8, 24, 30, 61, 200, 184, 162, 116];
    for (got, want) in straight.iter().zip(&expected_straight) {
        assert!(
            got.abs_diff(*want) <= 3,
            "疑似二次解预乘泛白：got={got}, want={want}"
        );
    }
}

#[test]
fn moonlight_tint_preserves_alpha_noop_and_softens_highlights() {
    let orig = Frame {
        width: 2,
        height: 1,
        rgba: vec![0, 0, 0, 0, 250, 240, 220, 255],
    };
    for s in [0.0, -0.5, f32::NAN, f32::NEG_INFINITY] {
        let mut f = orig.clone();
        apply_moonlight_tint(&mut f, s);
        assert_eq!(f.rgba, orig.rgba, "strength={s} 应严格保持原像素");
    }
    let mut tinted = orig.clone();
    apply_moonlight_tint(&mut tinted, 0.75);
    assert_eq!(&tinted.rgba[0..4], &[0, 0, 0, 0]);
    assert_eq!(tinted.rgba[7], 255);
    assert!(tinted.rgba[4] < orig.rgba[4]);
    assert!(tinted.rgba[5] < orig.rgba[5]);
    assert!(tinted.rgba[6] <= orig.rgba[6]);
    for px in tinted.rgba.chunks_exact(4) {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
    let mut maxed = orig.clone();
    apply_moonlight_tint(&mut maxed, 9.0);
    assert!(maxed.rgba[4] > 180 && maxed.rgba[6] > 200);
}

//! PNG 序列帧 IHDR 预检、非有限相位与极端尺寸边界回归测试。

use super::*;

#[test]
fn from_png_strip_and_ihdr_precheck_validate_before_decode() {
    fn fake_png_ihdr(chunk_len: u32, chunk_type: &[u8; 4], width: u32, height: u32) -> Vec<u8> {
        let mut buf = Vec::with_capacity(32);
        buf.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        buf.extend_from_slice(&chunk_len.to_be_bytes());
        buf.extend_from_slice(chunk_type);
        buf.extend_from_slice(&width.to_be_bytes());
        buf.extend_from_slice(&height.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf
    }

    // 正常解码官方 pixel-cat-v2/assets/idle.png（32×16，2 帧）。
    let png_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/mods/pixel-cat-v2/assets/idle.png");
    let png_bytes = std::fs::read(&png_path)
        .unwrap_or_else(|e| panic!("读取 {} 失败：{e}", png_path.display()));
    let strip = SpriteStrip::from_png_strip(&png_bytes, 2, (1, -2)).unwrap();
    assert_eq!(strip.frame_count(), 2);
    let f0 = strip.frame_at(0.0);
    assert_eq!(
        (f0.width, f0.height, f0.anchor_x, f0.anchor_y),
        (16, 16, 1, -2)
    );

    // frame_count 为 0 或超上限被拒。
    assert!(SpriteStrip::from_png_strip(&png_bytes, 0, (0, 0)).is_err());
    assert!(SpriteStrip::from_png_strip(&png_bytes, MAX_FRAMES_PER_STRIP + 1, (0, 0)).is_err());

    // 宽度不能被 frame_count 整除被拒，且错误信息含宽度与帧数。
    let err = SpriteStrip::from_png_strip(&png_bytes, 3, (0, 0))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("32") && err.contains("3") && err.contains("整除"),
        "{err}"
    );

    // IHDR 超 MAX_STRIP_DIM（无有效 zlib 载荷）在解码前即被拒。
    let too_wide = fake_png_ihdr(13, b"IHDR", MAX_STRIP_DIM + 1, 1);
    let err_wide = SpriteStrip::from_png_strip(&too_wide, 1, (0, 0))
        .unwrap_err()
        .to_string();
    assert!(
        err_wide.contains("超过上限") && !err_wide.contains("PNG 解码失败"),
        "{err_wide}"
    );
    let err_wide_raw = SpriteStrip::from_png_bytes(&too_wide, MAX_STRIP_DIM + 1, 1, (0, 0))
        .unwrap_err()
        .to_string();
    assert!(
        err_wide_raw.contains("超过上限") && !err_wide_raw.contains("PNG 解码失败"),
        "{err_wide_raw}"
    );
    let too_tall = fake_png_ihdr(13, b"IHDR", 1, MAX_STRIP_DIM + 1);
    assert!(
        SpriteStrip::from_png_strip(&too_tall, 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("超过上限")
    );

    // IHDR 边长在上限内但解码字节超 MAX_STRIP_BYTES（2048×2048×4 = 16 MiB）在解码前即被拒。
    let bomb = fake_png_ihdr(13, b"IHDR", 2048, 2048);
    let err_bomb = SpriteStrip::from_png_strip(&bomb, 1, (0, 0))
        .unwrap_err()
        .to_string();
    assert!(
        err_bomb.contains("超过上限") && !err_bomb.contains("PNG 解码失败"),
        "{err_bomb}"
    );
    let err_bomb_raw = SpriteStrip::from_png_bytes(&bomb, 2048, 1, (0, 0))
        .unwrap_err()
        .to_string();
    assert!(
        err_bomb_raw.contains("超过上限") && !err_bomb_raw.contains("PNG 解码失败"),
        "{err_bomb_raw}"
    );

    // 空数据、截断 PNG 头、非 PNG 魔数、异常 IHDR 长度或类型均被拒。
    assert!(
        SpriteStrip::from_png_strip(&[], 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("为空")
    );
    assert!(
        SpriteStrip::from_png_strip(&[137, 80, 78, 71], 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("不完整")
    );
    assert!(
        SpriteStrip::from_png_strip(&png_bytes[..20], 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("不完整")
    );
    assert!(
        SpriteStrip::from_png_strip(b"not-a-png-at-all-1234567890", 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("魔数")
    );
    assert!(
        SpriteStrip::from_png_strip(&fake_png_ihdr(12, b"IHDR", 16, 16), 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("IHDR")
    );
    assert!(
        SpriteStrip::from_png_strip(&fake_png_ihdr(13, b"tEXt", 16, 16), 1, (0, 0))
            .unwrap_err()
            .to_string()
            .contains("IHDR")
    );
}

#[test]
fn frame_index_and_frame_at_handle_non_finite_negative_and_normal_phases() {
    let strip = two_frame_strip();
    let frame0 = strip.frame_at(0.0).clone();
    let frame1 = strip.frame_at(1.0).clone();

    // 非有限浮点与负相位均安全回落/钳制到第 0 帧，绝不越界。
    for phase in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -0.0,
        -0.25,
        -1.0,
        -f32::MIN_POSITIVE,
        f32::MIN,
    ] {
        assert_eq!(strip.frame_index(phase), 0, "phase={phase:?}");
        assert_eq!(strip.frame_at(phase), &frame0, "phase={phase:?}");
    }

    // 正常 `[0, +∞)` 相位保持既有切片与上限钳制语义。
    assert_eq!(strip.frame_index(0.0), 0);
    assert_eq!(strip.frame_index(0.25), 0);
    assert_eq!(strip.frame_index(0.5), 1);
    assert_eq!(strip.frame_at(0.5), &frame1);
    assert_eq!(strip.frame_index(0.75), 1);
    assert_eq!(strip.frame_index(1.0), 1);
    assert_eq!(strip.frame_index(f32::MAX), 1);
    assert_eq!(strip.frame_at(f32::MAX), &frame1);

    // 单帧条带在任意边界相位下均返回第 0 帧。
    let single = SpriteStrip::from_horizontal_rgba(1, 1, 1, 1, (0, 0), &[9, 8, 7, 255]).unwrap();
    for phase in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.25, 0.5, 1.5] {
        assert_eq!(single.frame_index(phase), 0, "phase={phase:?}");
        assert_eq!(single.frame_at(phase).rgba, vec![9, 8, 7, 255]);
    }
}

#[test]
fn from_png_strip_handles_zero_dims_excess_frames_one_px_frames_and_negative_anchor() {
    fn fake_ihdr(width: u32, height: u32) -> Vec<u8> {
        let mut buf = Vec::with_capacity(29);
        buf.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(b"IHDR");
        buf.extend_from_slice(&width.to_be_bytes());
        buf.extend_from_slice(&height.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf
    }

    // width == 0 与 height == 0 均在 IHDR 预检与 from_png_strip 中被拒。
    for bad in [fake_ihdr(0, 4), fake_ihdr(4, 0), fake_ihdr(0, 0)] {
        assert!(
            parse_png_ihdr_dims(&bad)
                .unwrap_err()
                .to_string()
                .contains("不能为 0")
        );
        assert!(
            SpriteStrip::from_png_strip(&bad, 1, (0, 0))
                .unwrap_err()
                .to_string()
                .contains("不能为 0")
        );
    }

    // frame_count > width（无法整除）被拒，错误信息含宽度与帧数。
    let err = SpriteStrip::from_png_strip(&fake_ihdr(3, 2), 4, (0, 0))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("3") && err.contains("4") && err.contains("整除"),
        "{err}"
    );

    // frame_count == width（1px 宽帧）与负 anchor 偏移正常解码。
    let mut raw = Frame::empty(4, 2);
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    ];
    for (x, px) in colors.iter().enumerate() {
        for y in 0..2 {
            let i = (y * 4 + x) * 4;
            raw.rgba[i..i + 4].copy_from_slice(px);
        }
    }
    let png = raw.encode_png().unwrap();
    let strip = SpriteStrip::from_png_strip(&png, 4, (-3, -5)).unwrap();
    assert_eq!(strip.frame_count(), 4);
    for (idx, expected_px) in colors.iter().enumerate() {
        let phase = (idx as f32 + 0.1) / 4.0;
        let frame = strip.frame_at(phase);
        assert_eq!(
            (frame.width, frame.height, frame.anchor_x, frame.anchor_y),
            (1, 2, -3, -5)
        );
        assert_eq!(&frame.rgba[0..4], expected_px);
    }
}

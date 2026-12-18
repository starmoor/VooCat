//! PNG 序列帧形象包的单元测试（切片、镜像、边界校验与场景回退）。

use super::*;

fn two_frame_strip() -> SpriteStrip {
    // 4×2 条带，拆成 2 帧，每帧 2×2：
    // 帧 0 左侧红 (255,0,0,255)，右侧透明；帧 1 左侧绿 (0,255,0,255)，右侧蓝 (0,0,255,255)。
    let mut rgba = vec![0u8; 4 * 2 * 4];
    let mut put = |x: usize, y: usize, px: [u8; 4]| {
        let i = (y * 4 + x) * 4;
        rgba[i..i + 4].copy_from_slice(&px);
    };
    for y in 0..2 {
        put(0, y, [255, 0, 0, 255]);
        put(2, y, [0, 255, 0, 255]);
        put(3, y, [0, 0, 255, 255]);
    }
    SpriteStrip::from_horizontal_rgba(4, 2, 2, 2, (0, 0), &rgba).unwrap()
}

#[test]
fn strip_slices_phases_and_png_roundtrip_cleanly() {
    let strip = two_frame_strip();
    assert_eq!(strip.frame_count(), 2);
    assert_eq!(strip.frame_index(0.0), 0);
    assert_eq!(strip.frame_index(0.49), 0);
    assert_eq!(strip.frame_index(0.5), 1);
    assert_eq!(strip.frame_index(1.0), 1);
    assert_eq!(strip.frame_index(-1.0), 0);
    assert_eq!(strip.frame_index(2.5), 1);
    assert_eq!(strip.frame_index(f32::NAN), 0);

    // PNG 往返解码测试（复用 Frame::encode_png）。
    let mut raw = Frame::empty(4, 2);
    raw.rgba[0..4].copy_from_slice(&[200, 100, 50, 255]);
    raw.rgba[2 * 4..2 * 4 + 4].copy_from_slice(&[50, 180, 220, 255]);
    let png = raw.encode_png().unwrap();
    let decoded = SpriteStrip::from_png_bytes(&png, 2, 2, (0, 0)).unwrap();
    assert_eq!(decoded.frame_count(), 2);
    assert_eq!(&decoded.frame_at(0.0).rgba[0..4], &[200, 100, 50, 255]);
    assert_eq!(&decoded.frame_at(1.0).rgba[0..4], &[50, 180, 220, 255]);
}

#[test]
fn blit_supports_horizontal_mirror_and_graceful_fallback() {
    let mut pack = SpritePack::new();
    pack.insert("walk", two_frame_strip());
    assert_eq!(pack.len(), 1);
    assert!(!pack.is_empty());

    // 未覆盖的行为键返回 false，不修改目标缓冲。
    let mut untouched = Frame::empty(4, 4);
    assert!(!pack.blit_onto("sleep", 0.0, false, &mut untouched));
    assert!(untouched.rgba.iter().all(|&b| b == 0));

    // 帧 1 居中贴到 2×2 画布：左绿右蓝；facing_left 水平镜像后左蓝右绿。
    let mut right = Frame::empty(2, 2);
    assert!(pack.blit_onto("walk", 0.75, false, &mut right));
    assert_eq!(right.pixel(0, 0), Some([0, 255, 0, 255]));
    assert_eq!(right.pixel(1, 0), Some([0, 0, 255, 255]));

    let mut left = Frame::empty(2, 2);
    assert!(pack.blit_onto("walk", 0.75, true, &mut left));
    assert_eq!(left.pixel(0, 0), Some([0, 0, 255, 255]));
    assert_eq!(left.pixel(1, 0), Some([0, 255, 0, 255]));
}

#[test]
fn rejects_oversized_zero_and_malformed_strips() {
    // 零宽高、零帧数、超帧数、宽高不匹配。
    assert!(SpriteStrip::from_horizontal_rgba(0, 2, 2, 1, (0, 0), &[]).is_err());
    assert!(SpriteStrip::from_horizontal_rgba(2, 0, 2, 1, (0, 0), &[]).is_err());
    assert!(SpriteStrip::from_horizontal_rgba(2, 2, 2, 0, (0, 0), &[]).is_err());
    assert!(
        SpriteStrip::from_horizontal_rgba(130, 2, 2, MAX_FRAMES_PER_STRIP + 1, (0, 0), &[])
            .is_err()
    );
    assert!(SpriteStrip::from_horizontal_rgba(5, 2, 2, 2, (0, 0), &[0; 40]).is_err());
    // 超 4 MiB（1025 × 1025 × 4 > 4 MiB）或超 4096 边长。
    assert!(
        SpriteStrip::from_horizontal_rgba(1025, 1025, 1025, 1, (0, 0), &[])
            .unwrap_err()
            .to_string()
            .contains("超过上限")
    );
    assert!(
        SpriteStrip::from_horizontal_rgba(MAX_STRIP_DIM + 1, 1, MAX_STRIP_DIM + 1, 1, (0, 0), &[])
            .unwrap_err()
            .to_string()
            .contains("超过上限")
    );
    // 锚点偏移到画布外时安全裁切不 panic。
    let mut pack = SpritePack::new();
    pack.insert(
        "idle",
        SpriteStrip::from_horizontal_rgba(2, 2, 2, 1, (500, -500), &[255; 16]).unwrap(),
    );
    let mut tiny = Frame::empty(4, 4);
    assert!(pack.blit_onto("idle", 0.0, false, &mut tiny));
    assert!(tiny.rgba.iter().all(|&b| b == 0));
}

#[test]
fn scene_uses_sprite_when_matched_and_falls_back_to_vector_otherwise() {
    let mut pack = SpritePack::new();
    pack.insert("idle", two_frame_strip());
    let rig = whisker_core::rig::RigPose::from_pose(&whisker_core::pose::Pose::default());
    let look = crate::cat::Look::orange();

    let vector = crate::scene::render_rig_with_sprite(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        crate::scene::ShadowStyle::Dark,
        None,
    )
    .unwrap();
    let matched = crate::scene::render_rig_with_sprite(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        crate::scene::ShadowStyle::Dark,
        Some(crate::scene::SpriteOverlay {
            pack: &pack,
            behavior_key: "idle",
            phase: 0.25,
        }),
    )
    .unwrap();
    let unmatched = crate::scene::render_rig_with_sprite(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        crate::scene::ShadowStyle::Dark,
        Some(crate::scene::SpriteOverlay {
            pack: &pack,
            behavior_key: "sleep",
            phase: 0.25,
        }),
    )
    .unwrap();

    assert_ne!(matched.frame.rgba, vector.frame.rgba);
    assert_eq!(unmatched.frame.rgba, vector.frame.rgba);
}

#[test]
fn small_sprite_upscales_with_dpi_and_aligns_to_foot_baseline() {
    let solid = vec![255u8; 16 * 16 * 4];
    let strip = SpriteStrip::from_horizontal_rgba(16, 16, 16, 1, (0, 0), &solid).unwrap();
    let mut pack = SpritePack::new();
    pack.insert("idle", strip);

    let mut frame_1x = Frame::empty(192, 192);
    assert!(pack.blit_onto_scaled("idle", 0.0, false, 1.0, 150.0, &mut frame_1x));
    let (l1, t1, r1, b1) = frame_1x.opaque_bounds().unwrap();
    assert_eq!((r1 - l1 + 1, b1 - t1 + 1, b1), (128, 128, 149));

    let mut frame_2x = Frame::empty(384, 384);
    assert!(pack.blit_onto_scaled("idle", 0.0, false, 2.0, 150.0, &mut frame_2x));
    let (l2, t2, r2, b2) = frame_2x.opaque_bounds().unwrap();
    assert_eq!((r2 - l2 + 1, b2 - t2 + 1, b2), (256, 256, 299));
}

#[test]
fn strip_fps_drives_phase_and_normalizes_invalid_values() {
    assert_eq!(normalize_fps(0), DEFAULT_SPRITE_FPS);
    assert_eq!(normalize_fps(4), 4);
    assert_eq!(normalize_fps(999), MAX_SPRITE_FPS);

    let solid = vec![255u8; 32 * 16 * 4];
    let strip = SpriteStrip::from_horizontal_rgba(32, 16, 16, 2, (0, 0), &solid)
        .unwrap()
        .with_fps(4);
    assert_eq!(strip.fps(), 4);
    assert_eq!(strip.frame_index(strip.phase_at(0)), 0);
    assert_eq!(strip.frame_index(strip.phase_at(249)), 0);
    assert_eq!(strip.frame_index(strip.phase_at(250)), 1);
    assert_eq!(strip.frame_index(strip.phase_at(499)), 1);
    assert_eq!(strip.frame_index(strip.phase_at(500)), 0);

    let mut pack = SpritePack::new();
    pack.insert("idle", strip);
    assert_eq!(pack.phase_at("missing", 250), 0.0);
    assert!((pack.phase_at("idle", 250) - 0.5).abs() < 1e-5);
}

#[test]
fn pixel_cat_v2_idle_asset_renders_scaled_foot_aligned_and_animates_at_4fps() {
    use std::path::Path;
    use whisker_core::{pose::Pose, rig::RigPose, terrain::FOOT_Y};

    let png_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/mods/pixel-cat-v2/assets/idle.png");
    let png_bytes = std::fs::read(&png_path)
        .unwrap_or_else(|e| panic!("读取 {} 失败：{e}", png_path.display()));
    let strip = SpriteStrip::from_png_bytes(&png_bytes, 16, 2, (0, 0))
        .unwrap()
        .with_fps(4);
    assert_eq!(strip.frame_count(), 2);
    assert_eq!(strip.fps(), 4);

    // 统计原始 16×16 帧内有效像素的最小/最大行与底部透明留白行数。
    let f0 = strip.frame_at(0.0);
    let mut last_opaque_row = 0usize;
    let mut first_opaque_row = f0.height as usize;
    let mut first_opaque_col = f0.width as usize;
    let mut last_opaque_col = 0usize;
    for y in 0..f0.height as usize {
        for x in 0..f0.width as usize {
            let a = f0.rgba[(y * f0.width as usize + x) * 4 + 3];
            if a >= crate::frame::HIT_ALPHA_THRESHOLD {
                first_opaque_row = first_opaque_row.min(y);
                last_opaque_row = last_opaque_row.max(y);
                first_opaque_col = first_opaque_col.min(x);
                last_opaque_col = last_opaque_col.max(x);
            }
        }
    }
    let src_w = (last_opaque_col - first_opaque_col + 1) as i32;
    let src_h = (last_opaque_row - first_opaque_row + 1) as i32;
    let bottom_pad_rows = (f0.height as usize - 1 - last_opaque_row) as i32;

    let mut pack = SpritePack::new();
    pack.insert("idle", strip);
    let rig = RigPose::from_pose(&Pose::default());
    let look = crate::cat::Look::orange();

    let render_at = |scale: f32, ms: u64| {
        crate::scene::render_rig_with_sprite(
            &rig,
            &look,
            None,
            None,
            None,
            scale,
            &[],
            crate::scene::ShadowStyle::Dark,
            Some(crate::scene::SpriteOverlay {
                pack: &pack,
                behavior_key: "idle",
                phase: pack.phase_at("idle", ms),
            }),
        )
        .unwrap()
    };

    let s1_t0 = render_at(1.0, 0);
    let (l1, t1, r1, b1) = s1_t0.frame.opaque_bounds().unwrap();
    let (w1, h1) = (r1 - l1 + 1, b1 - t1 + 1);
    let factor_1x = (DEFAULT_SPRITE_LOGICAL_SIZE as i32) / 16;
    assert_eq!((w1, h1), (src_w * factor_1x, src_h * factor_1x));
    assert!(w1 > 16 && h1 > 16, "16×16 小图应按逻辑尺寸放大：{w1}×{h1}");
    assert_eq!(
        (b1 + 1) + bottom_pad_rows * factor_1x,
        FOOT_Y.round() as i32,
        "1x 帧底边应对齐 FOOT_Y 地面基线"
    );

    let s2_t0 = render_at(2.0, 0);
    let (l2, t2, r2, b2) = s2_t0.frame.opaque_bounds().unwrap();
    let (w2, h2) = (r2 - l2 + 1, b2 - t2 + 1);
    let factor_2x = factor_1x * 2;
    assert_eq!((w2, h2), (w1 * 2, h1 * 2), "2x DPI 物理像素尺寸应精确翻倍");
    assert_eq!(
        (b2 + 1) + bottom_pad_rows * factor_2x,
        (FOOT_Y * 2.0).round() as i32,
        "2x 帧底边应对齐 FOOT_Y * 2 地面基线"
    );

    // fps = 4（每帧 250 ms，2 帧周期 500 ms）：0 ms 与 250 ms 不同，500 ms 回到第 0 帧。
    let s1_t250 = render_at(1.0, 250);
    let s1_t500 = render_at(1.0, 500);
    assert_ne!(
        s1_t0.frame.rgba, s1_t250.frame.rgba,
        "fps=4 时 250ms 应切到第 2 帧"
    );
    assert_eq!(
        s1_t0.frame.rgba, s1_t500.frame.rgba,
        "fps=4 时 500ms 应循环回第 1 帧"
    );
}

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

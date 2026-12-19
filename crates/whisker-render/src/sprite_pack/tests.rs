//! PNG 序列帧形象包的单元测试（切片、镜像、缩放基线与场景回退）。
//! 子模块导航：`pixel-cat-v2` 样例资产渲染回归见 `tests/asset_v2.rs`，PNG IHDR 预检、非有限相位与极端尺寸边界回归见 `tests/png_bounds.rs`。

use super::*;

mod asset_v2;
mod png_bounds;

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

//! `pixel-cat-v2` 样例资产渲染回归：验证 16×16 序列帧按 DPI 放大、贴地对齐与 4fps 切换。

use super::super::*;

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

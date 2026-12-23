//! 平安夜绒红圣诞帽矢量绘制：奶油白蓬松帽檐、垂落丝绒红帽身与蓬松白毛球，随头部变换与镜像自然贴合。

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::{self, Canvas};

use super::{Look, rgb, rgba};

/// 平安夜绒红圣诞帽：斜戴在双耳之间的额顶，保留双耳轮廓，最高点留足上沿安全边距（绝不裁切 192×192 或贴纸）。
pub(super) fn draw_santa_hat(cv: &mut Canvas, look: &Look, head_t: Transform) {
    let velvet = rgb(0xC82D32);
    let velvet_deep = rgb(0x95_1B_22);
    let velvet_hi = rgba(0xE8_5A_5E, 168);
    let fur = rgb(0xFA_F6_EE);
    let fur_shade = rgb(0xE6_DC_CE);

    let cx = 128.0;
    let cy = 33.5;
    let hat_t = canvas::rotate_about((cx, cy), -8.0).post_concat(head_t);

    // 1. 绒红垂落帽身（先绘于帽檐后方，左后侧优雅折弯下垂）
    let mut crown = PathBuilder::new();
    crown.move_to(cx - 15.0, cy + 0.5);
    crown.cubic_to(
        cx - 16.5,
        cy - 11.5,
        cx - 8.5,
        cy - 20.5,
        cx + 1.5,
        cy - 19.5,
    );
    crown.cubic_to(
        cx + 11.5,
        cy - 18.5,
        cx + 15.5,
        cy - 8.5,
        cx + 15.0,
        cy + 0.5,
    );
    crown.quad_to(cx, cy + 3.2, cx - 15.0, cy + 0.5);
    crown.close();

    let mut droop = PathBuilder::new();
    droop.move_to(cx - 6.5, cy - 18.0);
    droop.cubic_to(
        cx - 16.0,
        cy - 20.0,
        cx - 23.0,
        cy - 13.0,
        cx - 21.5,
        cy - 3.5,
    );
    droop.cubic_to(
        cx - 18.0,
        cy - 3.0,
        cx - 14.5,
        cy - 6.5,
        cx - 11.5,
        cy - 10.5,
    );
    droop.close();

    if let (Some(crown_path), Some(droop_path)) = (crown.finish(), droop.finish()) {
        cv.outlined_union(
            &[&crown_path, &droop_path],
            velvet,
            look.outline,
            2.0,
            hat_t,
        );
        cv.clipped(&crown_path, hat_t, |layer| {
            // 右侧丝绒高光面
            if let Some(hi) = canvas::oval(cx - 1.0, cy - 17.5, cx + 11.0, cy - 7.5) {
                layer.fill(&hi, velvet_hi, Transform::identity());
            }
            // 折弯处丝绒暗褶
            let mut fold = PathBuilder::new();
            fold.move_to(cx - 10.5, cy - 12.5);
            fold.quad_to(cx - 2.0, cy - 10.0, cx + 4.5, cy - 14.0);
            if let Some(fold_path) = fold.finish() {
                layer.stroke(&fold_path, velvet_deep, 1.6, Transform::identity());
            }
            // 帽檐上方贴合投影
            if let Some(brim_shade) = canvas::oval(cx - 16.0, cy - 4.0, cx + 16.0, cy + 4.5) {
                layer.fill(&brim_shade, rgba(0x88_16_1D, 110), Transform::identity());
            }
        });
    }

    // 2. 垂落尖端蓬松奶油白毛球
    let px = cx - 21.5;
    let py = cy - 1.5;
    if let Some(pom) = PathBuilder::from_circle(px, py, 4.7) {
        cv.outlined(&pom, fur, look.outline, 1.8, hat_t);
        cv.clipped(&pom, hat_t, |layer| {
            if let Some(shade) = PathBuilder::from_circle(px + 1.4, py + 1.6, 3.8) {
                layer.fill(&shade, fur_shade, Transform::identity());
            }
            if let Some(hi) = PathBuilder::from_circle(px - 1.4, py - 1.5, 1.5) {
                layer.fill(&hi, rgba(0xFF_FF_FF, 210), Transform::identity());
            }
        });
    }

    // 3. 奶油白蓬松云朵感帽檐（多个交叠圆润绒团并集描边，贴合额顶弧度）
    let puffs = [
        canvas::oval(cx - 18.2, cy - 3.8, cx - 7.0, cy + 4.4),
        canvas::oval(cx - 11.2, cy - 4.8, cx + 0.8, cy + 4.8),
        canvas::oval(cx - 0.8, cy - 4.8, cx + 11.2, cy + 4.8),
        canvas::oval(cx + 7.0, cy - 3.8, cx + 18.2, cy + 4.4),
    ];
    let puff_refs: Vec<_> = puffs.iter().flatten().collect();
    if !puff_refs.is_empty() {
        cv.outlined_union(&puff_refs, fur, look.outline, 2.0, hat_t);
        // 帽檐下缘柔和暖灰奶油阴影
        let mut under = PathBuilder::new();
        under.move_to(cx - 15.0, cy + 2.2);
        under.quad_to(cx, cy + 4.2, cx + 15.0, cy + 2.2);
        if let Some(under_path) = under.finish() {
            cv.stroke(&under_path, fur_shade, 1.8, hat_t);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cat::{AccessoryKind, AccessorySet, Look, render_rig};
    use crate::sticker::{DEFAULT_STICKER_SCALE, render_transparent_sticker};
    use whisker_core::{
        pose::{BodyMode, Emotion, Pose},
        rig::RigPose,
        stats::Breed,
    };

    #[test]
    fn santa_hat_renders_unclipped_across_breeds_and_mixes_with_scarf_and_glasses() {
        let pose = Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            head_tilt: 8.0,
            ..Pose::default()
        };
        let rig = RigPose::from_pose(&pose);
        let combo = AccessorySet::EMPTY
            .equip(AccessoryKind::SantaHat)
            .equip(AccessoryKind::Scarf)
            .equip(AccessoryKind::Glasses);

        for breed in [
            Breed::OrangeTabby,
            Breed::CowCat,
            Breed::Calico,
            Breed::DragonLi,
            Breed::BritishShorthair,
            Breed::Ragdoll,
            Breed::Siamese,
            Breed::AmericanShorthair,
        ] {
            let base = Look::from_breed(breed);
            let plain = render_rig(&rig, &base, 1.0).unwrap();
            let worn = render_rig(&rig, &base.with_accessories(combo), 1.0).unwrap();
            let diag = worn.diagnostics();
            assert!(!diag.empty && !diag.is_clipped, "圣诞帽混搭不得裁切");
            assert_ne!(plain.rgba, worn.rgba, "佩戴圣诞帽应产生可见像素差异");

            let sticker = render_transparent_sticker(
                &rig,
                &base.with_accessories(combo),
                DEFAULT_STICKER_SCALE,
            )
            .unwrap();
            let s_diag = sticker.diagnostics();
            assert!(!s_diag.empty && !s_diag.is_clipped, "圣诞帽贴纸不得裁切");
        }
    }
}

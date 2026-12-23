//! 默认猫的躯干包络、关节四肢、肉垫与四节点尾巴绘制。
//!
//! 子模块导航：肉垫与白袜细节 `paw`，四节点尾巴采样与绘制 `tail`。

use std::cell::Cell;

use super::*;

mod paw;
mod tail;
pub(super) use paw::draw_articulated_paw;
pub(super) use tail::sample_cubic_tail;

thread_local! {
    static ACTIVE_LIMB_THICKNESS: Cell<f32> = const { Cell::new(1.0) };
}

pub(super) fn active_limb_thickness() -> f32 {
    ACTIVE_LIMB_THICKNESS.with(Cell::get)
}

fn set_active_limb_thickness(raw: f32) {
    let clamped = if raw.is_finite() {
        raw.clamp(0.88, 1.16)
    } else {
        1.0
    };
    ACTIVE_LIMB_THICKNESS.with(|cell| cell.set(clamped));
}

pub(super) fn draw_tail_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
) -> Option<()> {
    set_active_limb_thickness(rig.physique.limb_thickness);
    tail::draw_tail_rig(cv, rig, look, body_t)
}

/// 统一脊椎包络躯干：根据 `pelvis`、`chest`、`torso_back_arch`、`torso_belly_drop` 与
/// `sit_blend`/`lie_blend` 连续生成，站/坐/趴以及任意过渡中间态都有饱满流畅的轮廓。
/// 躯干包络的 4 段顺时针三次贝塞尔轮廓（与 `turn` 模块共享唯一几何来源）。
pub(super) struct TorsoCubics {
    pub(super) start: [f32; 2],
    pub(super) segs: [([f32; 2], [f32; 2], [f32; 2]); 4],
}

pub(super) fn torso_envelope_cubics(rig: &RigPose) -> TorsoCubics {
    set_active_limb_thickness(rig.physique.limb_thickness);
    let p = rig.pelvis;
    let c = rig.chest;
    let stand_w = (1.0 - rig.sit_blend - rig.lie_blend).clamp(0.0, 1.0);
    let width_delta = (rig.physique.torso_width - 1.0) * 28.0;
    let shoulder_w = if rig.physique.shoulder_width.is_finite() {
        rig.physique.shoulder_width.clamp(0.92, 1.14)
    } else {
        1.0
    };
    let muscle_tone = if rig.physique.muscle_tone.is_finite() {
        rig.physique.muscle_tone.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let shoulder_delta = if (shoulder_w - 1.0).abs() > 1e-5 {
        (shoulder_w - 1.0) * 26.0
    } else {
        0.0
    };
    let chest_lift = if muscle_tone > 1e-5 {
        muscle_tone * (2.6 + 1.4 * stand_w)
    } else {
        0.0
    };
    let back_y = rig.torso_back_arch
        - (rig.physique.belly_plump * 0.25).max(0.0)
        - if shoulder_delta != 0.0 || chest_lift != 0.0 {
            shoulder_delta * 0.35 + chest_lift * 0.35
        } else {
            0.0
        };
    let belly_base = if rig.physique.belly_plump.abs() > 1e-4 {
        (rig.torso_belly_drop + rig.physique.belly_plump * (0.45 + 0.55 * stand_w)).min(150.0)
    } else {
        rig.torso_belly_drop
    };
    let belly_y = if muscle_tone > 1e-5 {
        (belly_base - muscle_tone * 2.2 * stand_w).min(150.0)
    } else {
        belly_base
    };

    let rump_x = p[0] - 16.0 - 4.0 * rig.lie_blend - 2.0 * rig.sit_blend - width_delta;
    let rump_y = p[1] + 2.0 * rig.sit_blend;
    let chest_x = c[0]
        + 22.0
        + 6.0 * rig.sit_blend
        + 6.0 * rig.lie_blend
        + width_delta * 0.7
        + if shoulder_delta != 0.0 || chest_lift != 0.0 {
            shoulder_delta * 1.15 + chest_lift * 0.45
        } else {
            0.0
        };
    let chest_y = c[1] + 10.0 + 10.0 * rig.sit_blend + 10.0 * rig.lie_blend
        - if chest_lift != 0.0 {
            chest_lift * 0.65
        } else {
            0.0
        };
    let arch_hollow = ((126.0 - belly_y) * 0.48 * stand_w).clamp(0.0, 11.0);

    TorsoCubics {
        start: [rump_x, rump_y],
        segs: [
            // 臀部顺滑向上到背脊
            (
                [
                    rump_x - 3.0 * stand_w - 2.0 * rig.sit_blend,
                    (rump_y + back_y) * 0.5 - 8.0,
                ],
                [(rump_x + c[0]) * 0.5 - 6.0 * rig.sit_blend, back_y - 2.0],
                [(p[0] + c[0]) * 0.5 + 8.0 * rig.sit_blend, back_y],
            ),
            // 肩颈与饱满胸口
            (
                [
                    c[0] + 10.0 + shoulder_delta * 0.7,
                    back_y + 2.0 - chest_lift * 0.55,
                ],
                [
                    chest_x + 3.0 + shoulder_delta * 0.5,
                    c[1] - 6.0 + 10.0 * rig.lie_blend - chest_lift * 0.8,
                ],
                [chest_x, chest_y],
            ),
            // 腹部/底座下沿收弧回后臀（高拱背站姿时向上收腹呈倒 U 弧）
            (
                [chest_x + 2.0 * rig.sit_blend, belly_y],
                [(rump_x + chest_x) * 0.5 + 8.0, belly_y - arch_hollow],
                [(rump_x + chest_x) * 0.5 - 6.0, belly_y - arch_hollow * 0.85],
            ),
            (
                [rump_x + 6.0, belly_y + 1.0],
                [rump_x, rump_y + (belly_y - rump_y) * 0.65],
                [rump_x, rump_y],
            ),
        ],
    }
}

pub(super) fn torso_envelope_path(rig: &RigPose) -> Option<Path> {
    let cubics = torso_envelope_cubics(rig);
    let mut pb = PathBuilder::new();
    pb.move_to(cubics.start[0], cubics.start[1]);
    for (c1, c2, end) in cubics.segs {
        pb.cubic_to(c1[0], c1[1], c2[0], c2[1], end[0], end[1]);
    }
    pb.close();
    pb.finish()
}

/// 把两段式关节骨骼（hip -> knee -> paw）包成粗细渐变、末端圆润的有机猫腿路径。
/// 当后腿高举成“天线”时，雕刻出饱满毛茸大腿 -> 流畅膝弯 -> 纤细脚踝 -> 微膨大圆爪的真实猫腿比例。
pub(super) fn leg_capsule_path(leg: &LegRig) -> Option<Path> {
    let h = leg.hip;
    let k = leg.knee;
    let p = leg.paw;
    let (nx1, ny1) = perp_unit(h, k);
    let (nx2, ny2) = perp_unit(k, p);
    let (nmx, nmy) = norm2(nx1 + nx2, ny1 + ny2);
    let (dx, dy) = norm2(p[0] - k[0], p[1] - k[1]);

    let limb = active_limb_thickness();
    let limb_scaled = (limb - 1.0).abs() > 1e-5;

    // 高举天线腿：宽厚大腿根 -> 收窄小腿 -> 纤细脚踝 -> 饱满微张白爪
    if leg.pad_vis > 0.15 && (h[1] - p[1]) > 40.0 {
        let r_hip = if limb_scaled { 19.0 * limb } else { 19.0 };
        let r_knee = if limb_scaled { 10.8 * limb } else { 10.8 };
        let r_ankle = if limb_scaled { 6.4 * limb } else { 6.4 };
        let r_paw = if limb_scaled {
            (10.2 + 1.0 * leg.paw_spread) * limb
        } else {
            10.2 + 1.0 * leg.paw_spread
        };
        let ankle = [k[0] + (p[0] - k[0]) * 0.70, k[1] + (p[1] - k[1]) * 0.70];
        let tip_ext = r_paw * 1.25;

        let mut pb = PathBuilder::new();
        pb.move_to(h[0] + nx1 * r_hip, h[1] + ny1 * r_hip);
        pb.cubic_to(
            h[0] + (k[0] - h[0]) * 0.45 + nx1 * (r_hip * 0.92),
            h[1] + (k[1] - h[1]) * 0.45 + ny1 * (r_hip * 0.92),
            k[0] + nmx * r_knee,
            k[1] + nmy * r_knee,
            ankle[0] + nx2 * r_ankle,
            ankle[1] + ny2 * r_ankle,
        );
        pb.quad_to(
            ankle[0] + (p[0] - ankle[0]) * 0.5 + nx2 * (r_paw * 0.92),
            ankle[1] + (p[1] - ankle[1]) * 0.5 + ny2 * (r_paw * 0.92),
            p[0] + nx2 * r_paw,
            p[1] + ny2 * r_paw,
        );
        pb.cubic_to(
            p[0] + nx2 * (r_paw * 0.95) + dx * tip_ext,
            p[1] + ny2 * (r_paw * 0.95) + dy * tip_ext,
            p[0] - nx2 * (r_paw * 0.95) + dx * tip_ext,
            p[1] - ny2 * (r_paw * 0.95) + dy * tip_ext,
            p[0] - nx2 * r_paw,
            p[1] - ny2 * r_paw,
        );
        pb.quad_to(
            ankle[0] + (p[0] - ankle[0]) * 0.5 - nx2 * (r_paw * 0.92),
            ankle[1] + (p[1] - ankle[1]) * 0.5 - ny2 * (r_paw * 0.92),
            ankle[0] - nx2 * r_ankle,
            ankle[1] - ny2 * r_ankle,
        );
        pb.cubic_to(
            k[0] - nmx * r_knee,
            k[1] - nmy * r_knee,
            h[0] + (k[0] - h[0]) * 0.45 - nx1 * (r_hip * 0.92),
            h[1] + (k[1] - h[1]) * 0.45 - ny1 * (r_hip * 0.92),
            h[0] - nx1 * r_hip,
            h[1] - ny1 * r_hip,
        );
        pb.quad_to(
            h[0] - dx * (r_hip * 0.5),
            h[1] - dy * (r_hip * 0.5),
            h[0] + nx1 * r_hip,
            h[1] + ny1 * r_hip,
        );
        pb.close();
        return pb.finish();
    }

    let (hx, hy) = norm2(k[0] - h[0], k[1] - h[1]);
    let eff_width = if limb_scaled {
        (leg.width * limb).clamp(4.0, 36.0)
    } else {
        leg.width
    };
    let r_hip = eff_width * 0.56;
    let r_knee = eff_width * 0.47;
    let r_paw = eff_width * (0.45 + 0.08 * leg.paw_spread);
    let tip_ext = r_paw * 0.65;
    let hip_ext = r_hip * 0.72;

    let mut pb = PathBuilder::new();
    // 从大腿根一侧出发
    pb.move_to(h[0] + nx1 * r_hip, h[1] + ny1 * r_hip);
    // 经膝盖外侧到爪子一侧
    pb.quad_to(
        k[0] + nmx * r_knee,
        k[1] + nmy * r_knee,
        p[0] + nx2 * r_paw,
        p[1] + ny2 * r_paw,
    );
    // 圆润爪尖端帽
    pb.cubic_to(
        p[0] + nx2 * r_paw + dx * tip_ext,
        p[1] + ny2 * r_paw + dy * tip_ext,
        p[0] - nx2 * r_paw + dx * tip_ext,
        p[1] - ny2 * r_paw + dy * tip_ext,
        p[0] - nx2 * r_paw,
        p[1] - ny2 * r_paw,
    );
    // 经膝盖内侧回到大腿根另一侧
    pb.quad_to(
        k[0] - nmx * r_knee,
        k[1] - nmy * r_knee,
        h[0] - nx1 * r_hip,
        h[1] - ny1 * r_hip,
    );
    // 沿上臂骨方向做圆润肩/髋端帽，避免折角穿帮
    pb.cubic_to(
        h[0] - nx1 * r_hip - hx * hip_ext,
        h[1] - ny1 * r_hip - hy * hip_ext,
        h[0] + nx1 * r_hip - hx * hip_ext,
        h[1] + ny1 * r_hip - hy * hip_ext,
        h[0] + nx1 * r_hip,
        h[1] + ny1 * r_hip,
    );
    pb.close();
    pb.finish()
}

pub(super) fn perp_unit(a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let (ux, uy) = norm2(b[0] - a[0], b[1] - a[1]);
    (-uy, ux)
}

pub(super) fn norm2(x: f32, y: f32) -> (f32, f32) {
    let len = (x * x + y * y).sqrt();
    if len > 1e-4 {
        (x / len, y / len)
    } else {
        (0.0, -1.0)
    }
}

pub(super) fn draw_torso_markings(
    cv: &mut Canvas,
    rig: &RigPose,
    torso: &Path,
    look: &Look,
    body_t: Transform,
) {
    coat::draw_breed_torso_markings(cv, rig, torso, look, body_t);
}

/// 远侧两条腿（前远=1, 后远=3），坐姿或趴姿时两条远侧腿收在躯干内不再额外画，拎起悬空时全部画出。
pub(super) fn draw_far_legs_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
) -> Option<()> {
    set_active_limb_thickness(rig.physique.limb_thickness);
    let limb = active_limb_thickness();
    let limb_scaled = (limb - 1.0).abs() > 1e-5;
    let mx = if limb_scaled { 5.5 * limb } else { 5.5 };
    let my_top = if limb_scaled { 7.5 * limb } else { 7.5 };
    let my_bot = if limb_scaled { 0.5 * limb } else { 0.5 };
    let indices: &[usize] = if rig.dangle <= 0.15 && (rig.sit_blend > 0.6 || rig.lie_blend > 0.6) {
        &[]
    } else {
        &[1, 3]
    };
    for &i in indices {
        let leg = &rig.legs[i];
        let path = leg_capsule_path(leg)?;
        cv.outlined(&path, look.far, look.outline, LINE, body_t);
        if let Some(mitten) = canvas::oval(
            leg.paw[0] - mx,
            leg.paw[1] - my_top,
            leg.paw[0] + mx,
            leg.paw[1] + my_bot,
        ) {
            cv.fill(&mitten, look.cream, body_t);
        }
    }
    Some(())
}

/// 高举后腿的大腿橘猫虎斑（裁在腿轮廓内），增强立体与蓬松毛感。
pub(super) fn draw_raised_thigh_stripes(
    cv: &mut Canvas,
    leg: &LegRig,
    leg_path: &Path,
    look: &Look,
    body_t: Transform,
) {
    if !matches!(look.pattern, CoatPattern::Tabby | CoatPattern::ClassicTabby) {
        return;
    }
    let h = leg.hip;
    let k = leg.knee;
    let (nx, ny) = perp_unit(h, k);
    cv.clipped(leg_path, body_t, |layer| {
        for frac in [0.22, 0.44, 0.66, 0.88] {
            let cx = h[0] + (k[0] - h[0]) * frac;
            let cy = h[1] + (k[1] - h[1]) * frac;
            let span = 18.0 - frac * 6.0;
            let mut sb = PathBuilder::new();
            sb.move_to(cx - nx * span, cy - ny * span);
            sb.quad_to(cx + 1.5, cy - 2.5, cx + nx * span, cy + ny * span);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 3.6, Transform::identity());
            }
        }
    });
}

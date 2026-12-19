//! 默认猫的头部轮廓、双耳、捂眼肉垫、抹脸前爪与睡着符号绘制。
//! 子模块导航：面部五官与表情 `face`、捂眼与抹脸前爪 `paws`。

use super::*;

mod face;
mod paws;

pub(super) use face::draw_face_rig;
use face::draw_tongue_rig;
pub(super) use fx::draw_zzz;
pub(super) use paws::draw_cover_paws_rig;
use paws::draw_face_groom_paw_rig;

/// 朝右稳态的左右外耳与内耳基准控制点（与 `turn` 模块共享唯一几何来源）。
pub(super) type EarSpec = ((f32, f32), (f32, f32), (f32, f32), f32);
pub(super) const OUTER_EARS: [EarSpec; 2] = [
    ((94.0, 56.0), (121.0, 36.0), (94.0, 14.0), -1.0),
    ((133.0, 34.0), (162.0, 50.0), (156.0, 11.0), 1.0),
];
pub(super) const INNER_EARS: [EarSpec; 2] = [
    ((101.0, 51.0), (117.0, 39.0), (100.0, 23.0), -0.6),
    ((138.0, 38.0), (154.0, 48.0), (151.0, 20.0), 0.6),
];

#[inline]
pub(super) fn midpoint(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

pub(super) fn scale_about(pivot: (f32, f32), s: f32) -> Transform {
    if (s - 1.0).abs() > 1e-4 {
        Transform::from_translate(-pivot.0, -pivot.1)
            .post_scale(s, s)
            .post_translate(pivot.0, pivot.1)
    } else {
        Transform::identity()
    }
}

/// 内耳根部的奶油色小绒毛团。
pub(super) fn draw_ear_tuft(cv: &mut Canvas, center: (f32, f32), look: &Look, t: Transform) {
    if let Some(tuft) = canvas::oval(
        center.0 - 4.5,
        center.1 - 2.5,
        center.0 + 4.5,
        center.1 + 3.5,
    ) {
        cv.fill(&tuft, look.cream, t);
    }
}

/// 有机猫头轮廓：额头柔和微平，两侧面颊丰满带软萌颊毛感，下巴圆润收口。
pub(super) fn head_contour_path_with_chub(fur_puff: f32, cheek_chub: f32) -> Option<Path> {
    let puff = fur_puff * 2.4 + cheek_chub;
    let chin = (cheek_chub * 0.45).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(129.0, 34.0);
    pb.cubic_to(151.0, 34.0, 167.0 + puff, 48.0, 168.5 + puff, 67.5);
    pb.cubic_to(
        170.0 + puff,
        86.0,
        156.0 + chin,
        103.5 + chin * 0.5,
        129.0,
        104.0 + chin * 0.4,
    );
    pb.cubic_to(
        102.0 - chin,
        103.5 + chin * 0.5,
        88.0 - puff,
        86.0,
        89.5 - puff,
        67.5,
    );
    pb.cubic_to(91.0 - puff, 48.0, 107.0, 34.0, 129.0, 34.0);
    pb.close();
    pb.finish()
}

/// 有机叶形猫耳：外缘微鼓、内缘略收，耳尖圆润不生硬。
pub(super) fn ear_path(
    base_a: (f32, f32),
    base_b: (f32, f32),
    tip: (f32, f32),
    outward: f32,
) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let mid_a = (
        (base_a.0 + tip.0) * 0.5 + outward * 4.5,
        (base_a.1 + tip.1) * 0.5 - 2.0,
    );
    let mid_b = (
        (base_b.0 + tip.0) * 0.5 - outward * 1.5,
        (base_b.1 + tip.1) * 0.5 - 3.5,
    );
    pb.move_to(base_a.0, base_a.1);
    pb.quad_to(mid_a.0, mid_a.1, tip.0, tip.1);
    pb.quad_to(mid_b.0, mid_b.1, base_b.0, base_b.1);
    pb.close();
    pb.finish()
}

/// 外耳带内收耳根折片：向 `HEAD_CENTER` 收进头轮廓内部，大角度外转时不露出直底边缺口；
/// `tilt == 0` 时耳根完全埋在头轮廓下，外露轮廓与 `ear_path` 一致。
fn outer_ear_path(
    base_a: (f32, f32),
    base_b: (f32, f32),
    tip: (f32, f32),
    outward: f32,
) -> Option<Path> {
    let tuck = |p: (f32, f32)| {
        (
            p.0 + (HEAD_CENTER.0 - p.0) * 0.55,
            p.1 + (HEAD_CENTER.1 - p.1) * 0.55,
        )
    };
    let (root_a, root_b) = (tuck(base_a), tuck(base_b));
    let mid_a = (
        (base_a.0 + tip.0) * 0.5 + outward * 4.5,
        (base_a.1 + tip.1) * 0.5 - 2.0,
    );
    let mid_b = (
        (base_b.0 + tip.0) * 0.5 - outward * 1.5,
        (base_b.1 + tip.1) * 0.5 - 3.5,
    );
    let ext = |b: (f32, f32), m: (f32, f32)| (b.0 + (b.0 - m.0) * 0.38, b.1 + (b.1 - m.1) * 0.38);
    let (ext_a, ext_b) = (ext(base_a, mid_a), ext(base_b, mid_b));
    let mut pb = PathBuilder::new();
    pb.move_to(base_a.0, base_a.1);
    pb.quad_to(mid_a.0, mid_a.1, tip.0, tip.1);
    pb.quad_to(mid_b.0, mid_b.1, base_b.0, base_b.1);
    // 沿耳廓切线顺滑延入耳根，大角度外旋时不出现折角或直底边阶梯。
    pb.quad_to(ext_b.0, ext_b.1, root_b.0, root_b.1);
    pb.line_to(root_a.0, root_a.1);
    pb.quad_to(ext_a.0, ext_a.1, base_a.0, base_a.1);
    pb.close();
    pb.finish()
}

/// 头部绘制：局部坐标系仍以 `HEAD_CENTER` 为基准，先平移/旋转到 `rig.head` 与 `rig.head_tilt`。
pub(super) fn draw_head_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    base: Transform,
    origin: (f32, f32),
) -> Option<()> {
    // 必须先在朝右局部空间完成平移与歪头，最后再 post_concat(base) 镜像，否则朝左时支点错位（见 ARCHITECTURE.md §10）。
    let head_body = scale_about(HEAD_CENTER, rig.physique.head_scale)
        .post_concat(Transform::from_translate(
            rig.head[0] - HEAD_CENTER.0,
            rig.head[1] - HEAD_CENTER.1,
        ))
        .post_concat(canvas::rotate_about(
            (rig.head[0], rig.head[1]),
            rig.head_tilt,
        ));
    let head_local = head_body.post_concat(base);
    let head_t = head_local.post_translate(origin.0, origin.1);
    let ear_rot = |pivot: (f32, f32), tilt: f32| {
        scale_about(pivot, rig.physique.ear_scale)
            .post_concat(canvas::rotate_about(pivot, tilt))
            .post_concat(head_local)
            .post_translate(origin.0, origin.1)
    };
    // 有机叶形双耳在头后绘制，头轮廓盖住耳根。
    let tilts = [rig.ear_l, rig.ear_r];
    let ear_pivots = OUTER_EARS.map(|(a, b, _, _)| midpoint(a, b));
    for (idx, (((a, b, tip, outward), tilt), pivot)) in OUTER_EARS
        .into_iter()
        .zip(tilts)
        .zip(ear_pivots)
        .enumerate()
    {
        let ear_t = ear_rot(pivot, tilt);
        let outer = outer_ear_path(a, b, tip, outward)?;
        cv.outlined(
            &outer,
            coat::ear_fill_color(look, idx),
            look.outline,
            LINE,
            ear_t,
        );
    }
    for (((a, b, tip, outward), tilt), pivot) in INNER_EARS.into_iter().zip(tilts).zip(ear_pivots) {
        let ear_t = ear_rot(pivot, tilt);
        let inner = ear_path(a, b, tip, outward)?;
        cv.fill(&inner, look.pink, ear_t);
        draw_ear_tuft(cv, midpoint(a, b), look, ear_t);
    }

    let head_contour = head_contour_path_with_chub(rig.fur_puff, rig.physique.cheek_chub)?;
    cv.outlined(&head_contour, look.fur, look.outline, LINE, head_t);
    coat::draw_breed_head_markings(
        cv,
        &head_contour,
        head_t,
        1.0,
        look,
        rig.physique.senior_silver,
    );
    if rig.fur_puff > 0.62 {
        panic::draw_spiky_head_fur(cv, rig, look, head_t);
    }

    let defer_tongue = rig.face_groom > 0.05
        && rig.cover_eyes <= 0.05
        && rig.tongue_out > 0.05
        && rig.mouth_open <= 0.08;
    draw_face_rig(cv, rig, look, head_t, !defer_tongue)?;
    if look.accessory != AccessoryKind::None {
        accessory::draw_head_accessory(cv, rig, look, head_t);
    }
    if rig.cover_eyes > 0.05 {
        draw_cover_paws_rig(cv, rig, look, head_local, origin)?;
    } else if rig.face_groom > 0.05 {
        draw_face_groom_paw_rig(cv, rig, look, head_body, head_local, base, origin)?;
        if defer_tongue {
            draw_tongue_rig(cv, rig, look, head_t, false);
        }
    }
    if rig.lie_blend > 0.7 && rig.eye_open < 0.2 {
        draw_zzz(cv, head_t)?;
    } else if rig.dizzy > 0.02 && rig.cover_eyes <= 0.35 {
        fx::draw_dizzy_fx(cv, rig, look, head_t);
    }
    Some(())
}

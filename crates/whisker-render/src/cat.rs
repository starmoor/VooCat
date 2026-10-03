//! 默认猫的程序化骨骼画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。
//! 统一基于 `RigPose` 的 2D 骨骼关节绘制：连续脊椎包络躯干、两段式关节四肢（含肉垫与张开脚趾）、
//! 四节点蓬松尾巴、三层猫眼与动态舔毛小舌头。mod 换形象时改 Look 的配色，或另写一个 draw。

use tiny_skia::{Color, Path, PathBuilder, Transform};
use whisker_core::pose::{Collar, Emotion, HEAD_CENTER, Pose, Prop};
use whisker_core::rig::{LegRig, RigPose};

use crate::canvas::{self, Canvas};
use crate::frame::Frame;

/// 逻辑画布边长。
pub const CANVAS: u32 = 192;
/// 描边线宽，逻辑像素。
pub(crate) const LINE: f32 = 2.8;
/// 瞳孔恒为纯黑，不随虹膜配色变成金黄或其他浅色。
pub(crate) const PUPIL_RGBA: [u8; 4] = [0x16, 0x12, 0x12, 255];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fur: Color,
    pub stripe: Color,
    /// 远侧两条腿的毛色，比主体深一档。
    pub far: Color,
    pub cream: Color,
    pub outline: Color,
    pub pink: Color,
    /// 虹膜颜色（围绕纯黑瞳孔的一圈色环）。
    pub eye: Color,
    pub blush: Color,
}

impl Default for Look {
    fn default() -> Self {
        Self::orange()
    }
}

impl Look {
    /// 橘猫：暖橘毛色配琥珀色虹膜与纯黑瞳孔。
    pub fn orange() -> Look {
        Look {
            fur: rgb(0xF7_B0_55),
            stripe: rgb(0xDC_86_34),
            far: rgb(0xE1_96_44),
            cream: rgb(0xFF_EE_D4),
            outline: rgb(0x47_30_22),
            pink: rgb(0xF5_A3_9B),
            eye: rgb(0xD6_8C_2F),
            blush: rgb(0xF7_A0_9A),
        }
    }
}

pub(crate) fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

pub(crate) fn rgba(hex: u32, alpha: u8) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

/// 按抽象姿态画一只猫，返回像素尺寸的帧。缩放不是正数时按 1 处理。
pub fn render(pose: &Pose, look: &Look, scale: f32) -> Option<Frame> {
    let rig = RigPose::from_pose(pose);
    render_rig(&rig, look, scale)
}

/// 按 2D 骨骼姿态画一只猫，返回像素尺寸的帧。
pub fn render_rig(rig: &RigPose, look: &Look, scale: f32) -> Option<Frame> {
    let mut cv = Canvas::new(CANVAS, CANVAS, scale)?;
    draw_rig_at(&mut cv, rig, look, (0.0, 0.0))?;
    Some(cv.into_frame())
}

/// 把猫画到画布的 `(origin_x, origin_y)` 处，占 192×192 的逻辑区域。
pub fn draw_at(cv: &mut Canvas, pose: &Pose, look: &Look, origin: (f32, f32)) -> Option<()> {
    let rig = RigPose::from_pose(pose);
    draw_rig_at(cv, &rig, look, origin)
}

/// 把猫画到画布左上角。
pub fn draw(cv: &mut Canvas, pose: &Pose, look: &Look) -> Option<()> {
    draw_at(cv, pose, look, (0.0, 0.0))
}

/// 按 `RigPose` 把猫画到画布的 `origin` 处。
pub fn draw_rig_at(cv: &mut Canvas, rig: &RigPose, look: &Look, origin: (f32, f32)) -> Option<()> {
    let rig = finite_rig(*rig);
    let origin = (
        if origin.0.is_finite() { origin.0 } else { 0.0 },
        if origin.1.is_finite() { origin.1 } else { 0.0 },
    );
    let base = if rig.facing_scale >= 0.999 {
        Transform::identity()
    } else if rig.facing_scale <= -0.999 {
        Transform::from_scale(-1.0, 1.0).post_translate(CANVAS as f32, 0.0)
    } else {
        // 弹性 3/4 转身：横向最窄保持 64% 体积，绝不压成纸片一条线，并带轻微纵向弹跳
        let abs_s = rig.facing_scale.abs();
        let sign = if rig.facing_scale >= 0.0 { 1.0 } else { -1.0 };
        let sx = sign * (0.64 + 0.36 * abs_s);
        let sy = 1.0 + 0.06 * (1.0 - abs_s);
        let cx = CANVAS as f32 * 0.5;
        let fy = 150.0;
        Transform::from_translate(-cx, -fy)
            .post_scale(sx, sy)
            .post_translate(cx, fy)
    };
    let body_t = base.post_translate(origin.0, origin.1);

    // 0. 临时地面与落地扬尘（平时不显示，落地/狂奔时显现并柔和渐隐）
    if rig.ground_alpha > 0.01 || rig.landing_dust > 0.01 {
        draw_ground_fx(cv, &rig, origin);
    }

    if rig.prop == Prop::Nest {
        draw_nest(cv, look, body_t)?;
    }

    // 0.5 汤姆猫式惊恐狂奔速度线与风火轮尘烟
    if rig.panic_run > 0.08 {
        draw_panic_run_fx(cv, &rig, look, body_t);
    }

    // 1. 尾巴（四节点有机贝塞尔；炸毛时变成蓬松瓶刷尾）
    draw_tail_rig(cv, &rig, look, body_t)?;

    // 2. 远侧两条腿（前远=1, 后远=3）在躯干后面
    draw_far_legs_rig(cv, &rig, look, body_t)?;

    // 3. 有机脊椎包络躯干 + 近侧腿无缝融合（仅敲键盘/捂眼/舔毛时前腿单独叠加在胸前）
    let torso = torso_envelope_path(&rig)?;
    let typing = rig.prop == Prop::Keyboard;
    let covering = rig.cover_eyes > 0.05;
    let grooming = rig.hind_antenna > 0.12;
    let front_over_torso = typing || covering;
    let front_near_path = leg_capsule_path(&rig.legs[0])?;
    let front_far_path = leg_capsule_path(&rig.legs[1])?;
    let back_near_path = leg_capsule_path(&rig.legs[2])?;

    if grooming {
        // 舔毛时外侧撑地前腿（legs[1]）与躯干、高举大腿无缝融合，肩部更自然
        cv.outlined_union(
            &[&torso, &back_near_path, &front_far_path],
            look.fur,
            look.outline,
            LINE,
            body_t,
        );
    } else if front_over_torso {
        cv.outlined_union(
            &[&torso, &back_near_path],
            look.fur,
            look.outline,
            LINE,
            body_t,
        );
    } else {
        cv.outlined_union(
            &[&torso, &front_near_path, &back_near_path],
            look.fur,
            look.outline,
            LINE,
            body_t,
        );
    }

    // 4. 肚皮浅色绒毛与背部虎斑（裁在躯干内）；竖腿舔毛时高举大腿加橘猫虎斑
    draw_torso_markings(cv, &rig, &torso, look, body_t);
    if grooming {
        draw_raised_thigh_stripes(cv, &rig.legs[2], &back_near_path, look, body_t);
    }

    // 5. 小键盘道具（在坐姿胸前、前爪之下）
    if typing {
        draw_keyboard(cv, look, body_t)?;
    }

    // 5.5 舔毛时另一条后腿（后远腿=3）顺势摊在地面前方，露出白爪与粉肉垫
    if grooming {
        let back_far_path = leg_capsule_path(&rig.legs[3])?;
        cv.outlined(&back_far_path, look.fur, look.outline, LINE, body_t);
        draw_articulated_paw(cv, &rig.legs[3], look, body_t);
    }

    // 6. 前腿与白袜：舔毛时 legs[1] 已融合进躯干只需补白袜；敲键盘时双前爪搭在键盘上；其余姿态前近腿已无缝融进躯干
    if !covering {
        if grooming {
            draw_articulated_paw(cv, &rig.legs[1], look, body_t);
            cv.outlined(&front_near_path, look.fur, look.outline, LINE, body_t);
        } else if typing {
            cv.outlined(&front_far_path, look.fur, look.outline, LINE, body_t);
            draw_articulated_paw(cv, &rig.legs[1], look, body_t);
            cv.outlined(&front_near_path, look.fur, look.outline, LINE, body_t);
        }
        draw_articulated_paw(cv, &rig.legs[0], look, body_t);
    }

    // 7. 近侧后腿补白袜、趾缝与肉垫（大腿已无缝融合进躯干）
    draw_articulated_paw(cv, &rig.legs[2], look, body_t);

    // 7.2 惊恐炸毛时背部竖起锯齿状毛刺
    if rig.fur_puff > 0.6 {
        draw_spiky_back_fur(cv, &rig, look, body_t);
    }

    // 7.5 脖子上的装饰品/项圈（不渲染文字，纯精致饰品模型，可未来扩展更换）
    if rig.collar != Collar::None {
        draw_collar_rig(cv, &rig, look, body_t);
    }

    // 8. 头部（耳朵、软萌颊毛轮廓、三层猫眼、情绪表情、小鼻头、微笑/惊呼嘴与动态舌头）
    draw_head_rig(cv, &rig, look, base, origin)?;
    Some(())
}

fn finite_rig(mut r: RigPose) -> RigPose {
    let d = RigPose::default();
    let fix = |v: f32, def: f32| if v.is_finite() { v } else { def };
    let fix2 = |a: [f32; 2], def: [f32; 2]| [fix(a[0], def[0]), fix(a[1], def[1])];
    r.pelvis = fix2(r.pelvis, d.pelvis);
    r.chest = fix2(r.chest, d.chest);
    r.neck = fix2(r.neck, d.neck);
    r.head = fix2(r.head, d.head);
    r.head_tilt = fix(r.head_tilt, d.head_tilt);
    r.body_squash = fix(r.body_squash, d.body_squash).clamp(0.5, 1.5);
    r.torso_belly_drop = fix(r.torso_belly_drop, d.torso_belly_drop);
    r.torso_back_arch = fix(r.torso_back_arch, d.torso_back_arch);
    r.sit_blend = fix(r.sit_blend, d.sit_blend).clamp(0.0, 1.0);
    r.lie_blend = fix(r.lie_blend, d.lie_blend).clamp(0.0, 1.0);
    for i in 0..4 {
        r.legs[i].hip = fix2(r.legs[i].hip, d.legs[i].hip);
        r.legs[i].knee = fix2(r.legs[i].knee, d.legs[i].knee);
        r.legs[i].paw = fix2(r.legs[i].paw, d.legs[i].paw);
        r.legs[i].width = fix(r.legs[i].width, d.legs[i].width).clamp(6.0, 26.0);
        r.legs[i].paw_spread = fix(r.legs[i].paw_spread, d.legs[i].paw_spread).clamp(0.0, 1.0);
        r.legs[i].pad_vis = fix(r.legs[i].pad_vis, d.legs[i].pad_vis).clamp(0.0, 1.0);
        r.tail[i] = fix2(r.tail[i], d.tail[i]);
    }
    r.ear_l = fix(r.ear_l, d.ear_l);
    r.ear_r = fix(r.ear_r, d.ear_r);
    r.eye_open = fix(r.eye_open, d.eye_open).clamp(0.0, 1.0);
    r.eye_l = fix(r.eye_l, d.eye_l).clamp(0.0, 1.0);
    r.eye_r = fix(r.eye_r, d.eye_r).clamp(0.0, 1.0);
    r.gaze_x = fix(r.gaze_x, d.gaze_x).clamp(-1.0, 1.0);
    r.gaze_y = fix(r.gaze_y, d.gaze_y).clamp(-1.0, 1.0);
    r.blush = fix(r.blush, d.blush).clamp(0.0, 1.0);
    r.pupil_scale = fix(r.pupil_scale, d.pupil_scale).clamp(0.28, 1.4);
    r.tongue_out = fix(r.tongue_out, d.tongue_out).clamp(0.0, 1.0);
    r.lick_phase = fix(r.lick_phase, d.lick_phase);
    r.fur_puff = fix(r.fur_puff, d.fur_puff).clamp(0.0, 1.0);
    r.cover_eyes = fix(r.cover_eyes, d.cover_eyes).clamp(0.0, 1.0);
    r.cover_peek = fix(r.cover_peek, d.cover_peek).clamp(0.0, 1.0);
    r.hind_antenna = fix(r.hind_antenna, d.hind_antenna).clamp(0.0, 1.0);
    r.dangle = fix(r.dangle, d.dangle).clamp(0.0, 1.0);
    r.ground_alpha = fix(r.ground_alpha, d.ground_alpha).clamp(0.0, 1.0);
    r.landing_dust = fix(r.landing_dust, d.landing_dust).clamp(0.0, 1.0);
    r.panic_run = fix(r.panic_run, d.panic_run).clamp(0.0, 1.0);
    r.facing_scale = if r.facing_scale.is_finite() {
        r.facing_scale.clamp(-1.0, 1.0)
    } else if r.flip {
        -1.0
    } else {
        1.0
    };
    r
}

/// 统一脊椎包络躯干：根据 `pelvis`、`chest`、`torso_back_arch`、`torso_belly_drop` 与
/// `sit_blend`/`lie_blend` 连续生成，站/坐/趴以及任意过渡中间态都有饱满流畅的轮廓。
fn torso_envelope_path(rig: &RigPose) -> Option<Path> {
    let p = rig.pelvis;
    let c = rig.chest;
    let back_y = rig.torso_back_arch;
    let belly_y = rig.torso_belly_drop;
    let stand_w = (1.0 - rig.sit_blend - rig.lie_blend).clamp(0.0, 1.0);

    let rump_x = p[0] - 16.0 - 4.0 * rig.lie_blend - 2.0 * rig.sit_blend;
    let rump_y = p[1] + 2.0 * rig.sit_blend;
    let chest_x = c[0] + 22.0 + 6.0 * rig.sit_blend + 6.0 * rig.lie_blend;
    let chest_y = c[1] + 10.0 + 10.0 * rig.sit_blend + 10.0 * rig.lie_blend;

    let mut pb = PathBuilder::new();
    pb.move_to(rump_x, rump_y);
    // 臀部顺滑向上到背脊
    pb.cubic_to(
        rump_x - 3.0 * stand_w - 2.0 * rig.sit_blend,
        (rump_y + back_y) * 0.5 - 8.0,
        (rump_x + c[0]) * 0.5 - 6.0 * rig.sit_blend,
        back_y - 2.0,
        (p[0] + c[0]) * 0.5 + 8.0 * rig.sit_blend,
        back_y,
    );
    // 肩颈与饱满胸口
    pb.cubic_to(
        c[0] + 10.0,
        back_y + 2.0,
        chest_x + 3.0,
        c[1] - 6.0 + 10.0 * rig.lie_blend,
        chest_x,
        chest_y,
    );
    // 腹部/底座下沿收弧回后臀
    pb.cubic_to(
        chest_x + 2.0 * rig.sit_blend,
        belly_y,
        (rump_x + chest_x) * 0.5 + 8.0,
        belly_y,
        (rump_x + chest_x) * 0.5 - 6.0,
        belly_y,
    );
    pb.cubic_to(
        rump_x + 6.0,
        belly_y + 1.0,
        rump_x,
        rump_y + (belly_y - rump_y) * 0.65,
        rump_x,
        rump_y,
    );
    pb.close();
    pb.finish()
}

/// 把两段式关节骨骼（hip -> knee -> paw）包成粗细渐变、末端圆润的有机猫腿路径。
/// 当后腿高举成“天线”时，雕刻出饱满毛茸大腿 -> 流畅膝弯 -> 纤细脚踝 -> 微膨大圆爪的真实猫腿比例。
fn leg_capsule_path(leg: &LegRig) -> Option<Path> {
    let h = leg.hip;
    let k = leg.knee;
    let p = leg.paw;
    let (nx1, ny1) = perp_unit(h, k);
    let (nx2, ny2) = perp_unit(k, p);
    let (nmx, nmy) = norm2(nx1 + nx2, ny1 + ny2);
    let (dx, dy) = norm2(p[0] - k[0], p[1] - k[1]);

    // 高举天线腿：宽厚大腿根 -> 收窄小腿 -> 纤细脚踝 -> 饱满微张白爪
    if leg.pad_vis > 0.15 && (h[1] - p[1]) > 40.0 {
        let r_hip = 19.0;
        let r_knee = 10.8;
        let r_ankle = 6.4;
        let r_paw = 10.2 + 1.0 * leg.paw_spread;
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
    let r_hip = leg.width * 0.56;
    let r_knee = leg.width * 0.47;
    let r_paw = leg.width * (0.45 + 0.08 * leg.paw_spread);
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

fn perp_unit(a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let (ux, uy) = norm2(b[0] - a[0], b[1] - a[1]);
    (-uy, ux)
}

fn norm2(x: f32, y: f32) -> (f32, f32) {
    let len = (x * x + y * y).sqrt();
    if len > 1e-4 {
        (x / len, y / len)
    } else {
        (0.0, -1.0)
    }
}

fn draw_torso_markings(
    cv: &mut Canvas,
    rig: &RigPose,
    torso: &Path,
    look: &Look,
    body_t: Transform,
) {
    let cx = (rig.pelvis[0] + rig.chest[0]) * 0.5 + 12.0 * rig.sit_blend;
    let cy = (rig.pelvis[1] + rig.torso_belly_drop) * 0.5;
    let belly = canvas::oval(
        cx - 26.0,
        cy - 16.0 - 8.0 * rig.sit_blend,
        cx + 32.0,
        rig.torso_belly_drop + 4.0,
    );
    cv.clipped(torso, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        let start_x = rig.pelvis[0] - 2.0;
        for i in 0..3 {
            let x = start_x + i as f32 * 16.0;
            let y0 = rig.torso_back_arch - 3.0;
            let mut sb = PathBuilder::new();
            sb.move_to(x, y0);
            sb.quad_to(x + 3.5, y0 + 13.0, x - 2.0, y0 + 25.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 6.0, Transform::identity());
            }
        }
    });
}

/// 远侧两条腿（前远=1, 后远=3），坐姿时后远腿收在躯干内不再额外画，拎起悬空时全部画出。
fn draw_far_legs_rig(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) -> Option<()> {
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
            leg.paw[0] - 5.5,
            leg.paw[1] - 7.5,
            leg.paw[0] + 5.5,
            leg.paw[1] + 0.5,
        ) {
            cv.fill(&mitten, look.cream, body_t);
        }
    }
    Some(())
}

/// 高举后腿的大腿橘猫虎斑（裁在腿轮廓内），增强立体与蓬松毛感。
fn draw_raised_thigh_stripes(
    cv: &mut Canvas,
    leg: &LegRig,
    leg_path: &Path,
    look: &Look,
    body_t: Transform,
) {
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

/// 爪尖细节：奶油色白袜 + 趾缝；若脚掌朝向镜头（高举天线腿或摊在地的另一只后爪），
/// 画出饱满粉色掌心肉垫与四颗圆润小肉球。
fn draw_articulated_paw(cv: &mut Canvas, leg: &LegRig, look: &Look, t: Transform) {
    let p = leg.paw;
    let (ux, uy) = norm2(p[0] - leg.knee[0], p[1] - leg.knee[1]);
    let (nx, ny) = (-uy, ux);

    if leg.pad_vis > 0.15 {
        // 脚掌朝向镜头：奶油色毛绒白爪严丝合缝收在描边内，再画粉色大肉垫 + 4 颗圆肉球
        let raised = (leg.hip[1] - p[1]) > 40.0;
        let r = if raised {
            7.8 + 0.5 * leg.paw_spread
        } else {
            leg.width * 0.36
        };
        let cx = p[0] + ux * (if raised { 0.6 } else { -0.8 });
        let cy = p[1] + uy * (if raised { 0.6 } else { -0.8 });
        if let Some(mitten) = canvas::oval(cx - r, cy - r * 0.96, cx + r, cy + r * 0.92) {
            cv.fill(&mitten, look.cream, t);
        }

        let alpha = (leg.pad_vis * 250.0).clamp(0.0, 255.0) as u8;
        let pad_color = Color::from_rgba8(
            (look.pink.red() * 255.0) as u8,
            (look.pink.green() * 255.0) as u8,
            (look.pink.blue() * 255.0) as u8,
            alpha,
        );
        let pad_hi = Color::from_rgba8(255, 226, 224, (alpha as f32 * 0.6) as u8);
        let scale = if raised { 0.92 } else { 0.68 };

        // 掌心大肉垫
        let mx = cx - ux * (1.2 * scale);
        let my = cy - uy * (1.2 * scale);
        if let Some(main_pad) = canvas::oval(
            mx - 3.8 * scale,
            my - 3.0 * scale,
            mx + 3.8 * scale,
            my + 3.2 * scale,
        ) {
            cv.fill(&main_pad, pad_color, t);
        }
        if let Some(hi) = PathBuilder::from_circle(mx - 1.0 * scale, my - 0.8 * scale, 1.0 * scale)
        {
            cv.fill(&hi, pad_hi, t);
        }

        // 四颗扇形排列的粉色小肉球（沿爪尖方向展开）
        let beans = [
            (-4.6, 1.8, 1.45),
            (-1.6, 4.0, 1.65),
            (1.6, 4.0, 1.65),
            (4.6, 1.8, 1.45),
        ];
        for (lat, fwd, br) in beans {
            let bx = cx + nx * (lat * scale) + ux * (fwd * scale);
            let by = cy + ny * (lat * scale) + uy * (fwd * scale);
            if let Some(bean) = PathBuilder::from_circle(bx, by, br * scale) {
                cv.fill(&bean, pad_color, t);
            }
        }
        return;
    }

    let r = leg.width * (0.38 + 0.08 * leg.paw_spread);
    if let Some(mitten) = canvas::oval(p[0] - r, p[1] - r * 0.9, p[0] + r, p[1] + r * 0.7) {
        cv.fill(&mitten, look.cream, t);
    }
    let spread = leg.paw_spread;
    let mut toes = PathBuilder::new();
    let dx = 2.6 + 1.8 * spread;
    for side in [-1.0, 1.0] {
        let bx = p[0] + nx * side * dx;
        let by = p[1] + ny * side * dx;
        toes.move_to(bx - ux * 3.0, by - uy * 3.0);
        toes.line_to(bx + ux * 2.0, by + uy * 2.0);
    }
    if let Some(toes) = toes.finish() {
        cv.stroke(&toes, look.outline, 1.3, t);
    }
}

/// 在三次贝塞尔尾巴曲线上采样位置与单位法线。
fn sample_cubic_tail(t: &[[f32; 2]; 4], u: f32) -> ([f32; 2], (f32, f32)) {
    let m = 1.0 - u;
    let m2 = m * m;
    let u2 = u * u;
    let x = m2 * m * t[0][0] + 3.0 * m2 * u * t[1][0] + 3.0 * m * u2 * t[2][0] + u2 * u * t[3][0];
    let y = m2 * m * t[0][1] + 3.0 * m2 * u * t[1][1] + 3.0 * m * u2 * t[2][1] + u2 * u * t[3][1];
    let dx = 3.0 * m2 * (t[1][0] - t[0][0])
        + 6.0 * m * u * (t[2][0] - t[1][0])
        + 3.0 * u2 * (t[3][0] - t[2][0]);
    let dy = 3.0 * m2 * (t[1][1] - t[0][1])
        + 6.0 * m * u * (t[2][1] - t[1][1])
        + 3.0 * u2 * (t[3][1] - t[2][1]);
    let (tx, ty) = norm2(dx, dy);
    ([x, y], (-ty, tx))
}

/// 四节点蓬松尾巴：外轮廓描边 + 主毛色 + 尾梢深色虎斑；炸毛时变成蓬松炸刺的瓶刷尾。
fn draw_tail_rig(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) -> Option<()> {
    let t = rig.tail;
    let mut tb = PathBuilder::new();
    tb.move_to(t[0][0], t[0][1]);
    tb.cubic_to(t[1][0], t[1][1], t[2][0], t[2][1], t[3][0], t[3][1]);
    let tail = tb.finish()?;
    let width = 11.8 + rig.fur_puff * 5.2;

    // 炸毛瓶刷尾毛刺：沿真实贝塞尔曲线采样，先描外轮廓再与尾身无缝融合，绝不浮空穿帮
    let mut tail_spikes: Vec<Path> = Vec::new();
    if rig.fur_puff > 0.65 {
        let spike_amp = ((rig.fur_puff - 0.65) / 0.35).clamp(0.0, 1.0);
        for (idx, u) in [0.28f32, 0.50, 0.72, 0.90].into_iter().enumerate() {
            let (pt, (nx, ny)) = sample_cubic_tail(&t, u);
            let (tx, ty) = (ny, -nx);
            let reach = width * 0.48 + (7.5 + (idx % 2) as f32 * 2.0) * spike_amp;
            for side in [-1.0f32, 1.0] {
                let mut sb = PathBuilder::new();
                sb.move_to(pt[0] - tx * 4.5, pt[1] - ty * 4.5);
                sb.line_to(
                    pt[0] + nx * side * reach - tx * 2.0,
                    pt[1] + ny * side * reach - ty * 2.0,
                );
                sb.line_to(pt[0] + tx * 4.5, pt[1] + ty * 4.5);
                sb.close();
                if let Some(sp) = sb.finish() {
                    cv.stroke(&sp, look.outline, LINE * 1.4, body_t);
                    tail_spikes.push(sp);
                }
            }
        }
    }

    cv.stroke(&tail, look.outline, width + 5.6, body_t);
    for sp in &tail_spikes {
        cv.fill(sp, look.fur, body_t);
    }
    cv.stroke(&tail, look.fur, width, body_t);

    let mut tip = PathBuilder::new();
    let (mx, my) = ((t[2][0] + t[3][0]) * 0.5, (t[2][1] + t[3][1]) * 0.5);
    tip.move_to(mx, my);
    tip.line_to(t[3][0], t[3][1]);
    if let Some(tip) = tip.finish() {
        cv.stroke(&tip, look.stripe, width - 0.3, body_t);
    }
    Some(())
}

/// 临时地面与落地扬尘特效：平时完全隐藏，落地/奔跑时浮现并在动画结束后柔和渐隐。
fn draw_ground_fx(cv: &mut Canvas, rig: &RigPose, origin: (f32, f32)) {
    let t = Transform::from_translate(origin.0, origin.1);
    if rig.ground_alpha > 0.01 {
        let a = rig.ground_alpha.clamp(0.0, 1.0);
        // 柔和的椭圆形虚拟地面台面 + 脚底接触阴影（浅色/深色桌面都清晰自然）
        if let Some(floor) = canvas::oval(24.0, 145.5, 168.0, 163.5) {
            cv.fill(&floor, rgba(0xC8_B8_A2, (145.0 * a) as u8), t);
            cv.stroke(&floor, rgba(0x6E_58_44, (135.0 * a) as u8), 1.8, t);
        }
        if let Some(shadow) = canvas::oval(46.0, 148.5, 146.0, 159.0) {
            cv.fill(&shadow, rgba(0x4A_36_26, (105.0 * a) as u8), t);
        }
    }
    if rig.landing_dust > 0.01 {
        let d = rig.landing_dust.clamp(0.0, 1.0);
        let spread = 1.0 - d;
        let fill_a = (d * 205.0) as u8;
        let rim_a = (d * 130.0) as u8;
        for side in [-1.0f32, 1.0] {
            for (reach, r) in [(36.0, 7.8), (52.0, 5.5), (65.0, 4.0)] {
                let cx = 96.0 + side * (reach + 16.0 * spread);
                let cy = 148.0 - 4.5 * spread - (r * 0.4);
                let rx = r * (1.2 + 0.45 * spread);
                let ry = r * (0.78 + 0.22 * spread);
                if let Some(puff) = canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry) {
                    cv.fill(&puff, rgba(0xF0_E4_D2, fill_a), t);
                    cv.stroke(&puff, rgba(0x9E_88_70, rim_a), 1.3, t);
                }
            }
        }
    }
}

/// 惊恐炸毛时背部拱起一排自然连体的蓬松毛簇（无底边接缝）。
fn draw_spiky_back_fur(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let amp = ((rig.fur_puff - 0.6) / 0.4).clamp(0.0, 1.0);
    let x0 = rig.pelvis[0] - 6.0;
    let x1 = rig.chest[0] - 8.0;
    let y_top = rig.torso_back_arch + 2.5;
    for i in 0..4 {
        let u = i as f32 / 3.0;
        let bx = x0 + (x1 - x0) * u;
        let arch_y = y_top + (u - 0.5).powi(2) * 12.0;
        let h = (8.0 + (1.0 - (u - 0.5).abs() * 1.4) * 5.0) * amp;
        let lean = -3.0 + (u - 0.5) * 7.0;
        // 填充根部深入背部轮廓，与猫背毛色自然融为一体
        let mut fill_pb = PathBuilder::new();
        fill_pb.move_to(bx - 5.2, arch_y + 4.5);
        fill_pb.quad_to(bx - 2.5, arch_y - h * 0.45, bx + lean, arch_y - h);
        fill_pb.quad_to(bx + 2.8, arch_y - h * 0.45, bx + 5.2, arch_y + 4.5);
        fill_pb.close();
        if let Some(fill_p) = fill_pb.finish() {
            cv.fill(&fill_p, look.fur, body_t);
        }
        // 只描外侧两条弧边，不封底边
        let mut edge_pb = PathBuilder::new();
        edge_pb.move_to(bx - 4.8, arch_y + 0.5);
        edge_pb.quad_to(bx - 2.5, arch_y - h * 0.45, bx + lean, arch_y - h);
        edge_pb.quad_to(bx + 2.8, arch_y - h * 0.45, bx + 4.8, arch_y + 0.5);
        if let Some(edge_p) = edge_pb.finish() {
            cv.stroke(&edge_p, look.outline, 2.2, body_t);
        }
    }
}

/// 汤姆猫式惊恐狂奔特效：脚下风火轮残影 + 身后速度线。
fn draw_panic_run_fx(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    let a = (rig.panic_run * 210.0).clamp(0.0, 235.0) as u8;
    // 脚下风火轮旋转残影圈（暖橘 + 棕褐动感环，浅/深背景都清晰）
    for cx in [70.0f32, 112.0] {
        if let Some(wheel) = canvas::oval(cx - 19.0, 125.0, cx + 19.0, 152.0) {
            cv.stroke(&wheel, rgba(0xF0_A4_48, a), 3.4, body_t);
        }
        if let Some(inner) = canvas::oval(cx - 13.0, 129.0, cx + 13.0, 148.0) {
            cv.stroke(
                &inner,
                rgba(0x8C_55_28, (a as f32 * 0.78) as u8),
                2.2,
                body_t,
            );
        }
    }
    // 身后水平速度线
    let mut lines = PathBuilder::new();
    for (x, y, len) in [(10.0, 82.0, 24.0), (4.0, 102.0, 30.0), (14.0, 122.0, 22.0)] {
        lines.move_to(x, y);
        lines.line_to(x + len, y);
    }
    if let Some(lines) = lines.finish() {
        cv.stroke(
            &lines,
            rgba(0x47_30_22, (a as f32 * 0.8) as u8),
            2.2,
            body_t,
        );
    }
    let _ = look;
}

/// 脖子上的装饰品/项圈（纯精致饰品模型，不渲染文字，可扩展更换不同款式）。
fn draw_collar_rig(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    // 项圈贴合在颈部与下巴下方之间，随低头/躺卧自然跟随
    let nx = rig.neck[0] * 0.45 + rig.head[0] * 0.55;
    let ny = rig.head[1] + 29.0;
    let red = rgb(0xD9_48_4F);
    let gold = rgb(0xF5_C5_4A);
    let gold_hi = rgb(0xFF_EE_A8);

    // 弧形红项圈带子
    let mut band = PathBuilder::new();
    band.move_to(nx - 21.0, ny - 4.0);
    band.quad_to(nx, ny + 8.5, nx + 21.0, ny - 4.0);
    if let Some(band) = band.finish() {
        cv.stroke(&band, look.outline, 9.2, body_t);
        cv.stroke(&band, red, 5.2, body_t);
    }

    match rig.collar {
        Collar::None => {}
        Collar::FishTag => {
            // 小金环 + 精致小鱼吊坠（不渲染文字）
            if let Some(ring) = PathBuilder::from_circle(nx + 1.0, ny + 5.5, 2.6) {
                cv.outlined(&ring, gold_hi, look.outline, 1.5, body_t);
            }
            let cy = ny + 12.2;
            let cx = nx + 1.0;
            let mut fish = PathBuilder::new();
            fish.move_to(cx - 7.5, cy - 3.6);
            fish.line_to(cx - 4.2, cy);
            fish.line_to(cx - 7.5, cy + 3.6);
            fish.quad_to(cx - 5.2, cy, cx - 7.5, cy - 3.6);
            fish.close();
            if let Some(tail) = fish.finish()
                && let Some(body) = canvas::oval(cx - 4.8, cy - 4.6, cx + 8.2, cy + 4.6)
            {
                cv.outlined_union(&[&tail, &body], gold, look.outline, 1.7, body_t);
            }
            if let Some(shine) = canvas::oval(cx - 1.5, cy - 3.0, cx + 4.0, cy - 1.0) {
                cv.fill(&shine, gold_hi, body_t);
            }
        }
        Collar::Bell => {
            if let Some(bell) = PathBuilder::from_circle(nx + 1.0, ny + 9.5, 5.2) {
                cv.outlined(&bell, gold, look.outline, 1.7, body_t);
            }
            if let Some(shine) = PathBuilder::from_circle(nx - 0.8, ny + 7.8, 1.6) {
                cv.fill(&shine, gold_hi, body_t);
            }
        }
        Collar::Bowtie => {
            let cx = nx + 1.0;
            let cy = ny + 5.0;
            if let (Some(l), Some(r), Some(mid)) = (
                canvas::rounded_tri((cx - 12.0, cy - 5.5), (cx - 12.0, cy + 5.5), (cx, cy), 2.0),
                canvas::rounded_tri((cx + 12.0, cy - 5.5), (cx + 12.0, cy + 5.5), (cx, cy), 2.0),
                PathBuilder::from_circle(cx, cy, 3.4),
            ) {
                cv.outlined_union(&[&l, &r, &mid], red, look.outline, 1.7, body_t);
            }
        }
    }
}

/// 有机猫头轮廓：额头柔和微平，两侧面颊丰满带软萌颊毛感，下巴圆润收口。
fn head_contour_path(fur_puff: f32) -> Option<Path> {
    let puff = fur_puff * 2.4;
    let mut pb = PathBuilder::new();
    pb.move_to(129.0, 34.0);
    pb.cubic_to(151.0, 34.0, 167.0 + puff, 48.0, 168.5 + puff, 67.5);
    pb.cubic_to(170.0 + puff, 86.0, 156.0, 103.5, 129.0, 104.0);
    pb.cubic_to(102.0, 103.5, 88.0 - puff, 86.0, 89.5 - puff, 67.5);
    pb.cubic_to(91.0 - puff, 48.0, 107.0, 34.0, 129.0, 34.0);
    pb.close();
    pb.finish()
}

/// 有机叶形猫耳：外缘微鼓、内缘略收，耳尖圆润不生硬。
fn ear_path(base_a: (f32, f32), base_b: (f32, f32), tip: (f32, f32), outward: f32) -> Option<Path> {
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

/// 猫窝：软边垫子加内圈高光，猫趴在上面睡。
fn draw_nest(cv: &mut Canvas, look: &Look, body_t: Transform) -> Option<()> {
    let rim = canvas::oval(28.0, 118.0, 178.0, 158.0)?;
    let inner = canvas::oval(38.0, 125.0, 168.0, 152.0)?;
    let cushion = canvas::oval(48.0, 130.0, 158.0, 148.0);
    cv.outlined(&rim, rgb(0xD8_85_80), look.outline, LINE, body_t);
    cv.fill(&inner, rgb(0xF1_B4_AE), body_t);
    if let Some(c) = &cushion {
        cv.fill(c, rgb(0xF9_CF_CA), body_t);
    }
    Some(())
}

/// 小键盘：圆角底板加两排键帽。画在身体之后、前爪之前，爪子才像搭在键盘上。
fn draw_keyboard(cv: &mut Canvas, look: &Look, body_t: Transform) -> Option<()> {
    let board = canvas::rounded_rect(104.0, 138.0, 176.0, 154.0, 4.0)?;
    cv.outlined(&board, rgb(0x64_74_8B), look.outline, 2.2, body_t);
    for row in 0..2 {
        for col in 0..6 {
            let (x, y) = (108.0 + col as f32 * 11.2, 141.5 + row as f32 * 6.0);
            if let Some(key) = canvas::rounded_rect(x, y, x + 8.6, y + 4.4, 1.2) {
                cv.fill(&key, rgb(0xF1_F5_F9), body_t);
            }
        }
    }
    Some(())
}

/// 头部绘制：局部坐标系仍以 `HEAD_CENTER` 为基准，先平移/旋转到 `rig.head` 与 `rig.head_tilt`。
fn draw_head_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    base: Transform,
    origin: (f32, f32),
) -> Option<()> {
    // 必须先在朝右局部空间完成平移与歪头，最后再 post_concat(base) 镜像，否则朝左时支点错位（见 ARCHITECTURE.md §10）。
    let head_local =
        Transform::from_translate(rig.head[0] - HEAD_CENTER.0, rig.head[1] - HEAD_CENTER.1)
            .post_concat(canvas::rotate_about(
                (rig.head[0], rig.head[1]),
                rig.head_tilt,
            ))
            .post_concat(base);
    let head_t = head_local.post_translate(origin.0, origin.1);
    let ear_rot = |pivot: (f32, f32), tilt: f32| {
        canvas::rotate_about(pivot, tilt)
            .post_concat(head_local)
            .post_translate(origin.0, origin.1)
    };
    let midpoint = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);

    // 有机叶形双耳在头后绘制，头轮廓盖住耳根。
    let ears = [
        ((94.0, 56.0), (121.0, 36.0), (94.0, 14.0), -1.0, rig.ear_l),
        ((133.0, 34.0), (162.0, 50.0), (156.0, 11.0), 1.0, rig.ear_r),
    ];
    let ear_pivots = ears.map(|(a, b, _, _, _)| midpoint(a, b));
    for ((a, b, tip, outward, tilt), pivot) in ears.into_iter().zip(ear_pivots) {
        let ear_t = ear_rot(pivot, tilt);
        let outer = ear_path(a, b, tip, outward)?;
        cv.outlined(&outer, look.fur, look.outline, LINE, ear_t);
    }
    let inners = [
        ((101.0, 51.0), (117.0, 39.0), (100.0, 23.0), -0.6, rig.ear_l),
        ((138.0, 38.0), (154.0, 48.0), (151.0, 20.0), 0.6, rig.ear_r),
    ];
    for ((a, b, tip, outward, tilt), pivot) in inners.into_iter().zip(ear_pivots) {
        let ear_t = ear_rot(pivot, tilt);
        let inner = ear_path(a, b, tip, outward)?;
        cv.fill(&inner, look.pink, ear_t);
        let tuft_c = midpoint(a, b);
        if let Some(tuft) = canvas::oval(
            tuft_c.0 - 4.5,
            tuft_c.1 - 2.5,
            tuft_c.0 + 4.5,
            tuft_c.1 + 3.5,
        ) {
            cv.fill(&tuft, look.cream, ear_t);
        }
    }

    let head_contour = head_contour_path(rig.fur_puff)?;
    cv.outlined(&head_contour, look.fur, look.outline, LINE, head_t);
    let mut hb = PathBuilder::new();
    for (x, len) in [(117.0, 12.0), (129.0, 14.5), (141.0, 12.0)] {
        hb.move_to(x - 0.8, 33.5);
        hb.quad_to(x + 0.6, 33.5 + len * 0.55, x - 0.4, 33.5 + len);
    }
    for (x0, y0, x1, y1) in [
        (89.0, 62.0, 99.0, 64.0),
        (88.5, 70.0, 98.5, 71.0),
        (169.0, 62.0, 159.0, 64.0),
        (169.5, 70.0, 159.5, 71.0),
    ] {
        hb.move_to(x0, y0);
        hb.line_to(x1, y1);
    }
    let marks = hb.finish();
    let muzzle = canvas::oval(113.0, 74.0, 155.0, 100.0);
    cv.clipped(&head_contour, head_t, |layer| {
        if let Some(m) = &muzzle {
            layer.fill(m, look.cream, Transform::identity());
        }
        if let Some(marks) = &marks {
            layer.stroke(marks, look.stripe, 3.8, Transform::identity());
        }
    });

    draw_face_rig(cv, rig, look, head_t)?;
    if rig.cover_eyes > 0.05 {
        draw_cover_paws_rig(cv, rig, look, head_local, origin)?;
    }
    if rig.lie_blend > 0.7 && rig.eye_open < 0.2 {
        draw_zzz(cv, head_t)?;
    }
    Some(())
}

/// 输密码时举到眼前的双前爪。
fn draw_cover_paws_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    head_local: Transform,
    origin: (f32, f32),
) -> Option<()> {
    let base_y = 112.0 - 46.0 * rig.cover_eyes;
    let peek_dx = 5.0 * rig.cover_peek;
    let peek_dy = 9.0 * rig.cover_peek;
    let paws = [
        (117.0 - peek_dx, base_y + peek_dy, -12.0),
        (151.0 + peek_dx, base_y + peek_dy, 12.0),
    ];
    for (cx, cy, tilt) in paws {
        let paw_t = canvas::rotate_about((cx, cy), tilt)
            .post_concat(head_local)
            .post_translate(origin.0, origin.1);
        let paw = canvas::rounded_rect(cx - 12.0, cy - 11.0, cx + 12.0, cy + 16.0, 10.0)?;
        cv.outlined(&paw, look.fur, look.outline, LINE, paw_t);
        if let Some(tip) = canvas::oval(cx - 8.5, cy - 8.5, cx + 8.5, cy + 2.5) {
            cv.fill(&tip, look.cream, paw_t);
        }
        let mut toes = PathBuilder::new();
        for dx in [-3.5, 3.5] {
            toes.move_to(cx + dx, cy - 9.5);
            toes.line_to(cx + dx, cy - 3.5);
        }
        if let Some(toes) = toes.finish() {
            cv.stroke(&toes, look.outline, 1.8, paw_t);
        }
    }
    Some(())
}

/// 趴着睡着时头上飘三串 z。
fn draw_zzz(cv: &mut Canvas, head_t: Transform) -> Option<()> {
    let t = head_t;
    for (i, (x, y, size)) in [(176.0, 30.0, 6.0), (186.0, 16.0, 4.5), (192.0, 5.0, 3.2)]
        .iter()
        .enumerate()
    {
        let phase = (i as f32) * 2.1;
        let bob = phase.sin() * 1.5;
        let mut pb = PathBuilder::new();
        pb.move_to(x - size, y + bob - size * 0.5);
        pb.line_to(x + size, y + bob - size * 0.5);
        pb.line_to(x - size, y + bob + size * 0.5);
        pb.line_to(x + size, y + bob + size * 0.5);
        if let Some(z) = pb.finish() {
            cv.stroke(&z, rgba(0x4A_33_24, 150), 1.8, t);
        }
    }
    Some(())
}

/// 三层猫眼 + 鼻头 + 微笑嘴 + 舔毛粉色小舌头 + 腮红 + 胡须。
fn draw_face_rig(cv: &mut Canvas, rig: &RigPose, look: &Look, head_t: Transform) -> Option<()> {
    let pupil_color = Color::from_rgba8(PUPIL_RGBA[0], PUPIL_RGBA[1], PUPIL_RGBA[2], PUPIL_RGBA[3]);
    let focused_down = rig.hind_antenna > 0.15;
    let sides = [(117.0, rig.eye_l, -1.0f32), (151.0, rig.eye_r, 1.0f32)];
    for (ex, side, dir) in sides {
        let ey = 66.0;
        let open = (rig.eye_open * side).clamp(0.0, 1.0);
        if open < 0.12 {
            let mut pb = PathBuilder::new();
            pb.move_to(ex - 9.5, ey - 0.5);
            pb.quad_to(ex, ey + 7.0, ex + 9.5, ey - 0.5);
            let closed = pb.finish()?;
            cv.stroke(&closed, look.outline, 2.4, head_t);
            continue;
        }
        let ry = 12.2 * open;
        // 舔毛时用杏仁形下垂眼眶（上缘自然低垂，无多余圆形眼眶线），呈现专注低头神态
        let eye_shape = if focused_down {
            let mut eb = PathBuilder::new();
            eb.move_to(ex - 9.8, ey - ry * 0.12);
            eb.quad_to(ex, ey - ry * 0.52, ex + 9.8, ey - ry * 0.18);
            eb.cubic_to(
                ex + 10.0,
                ey + ry * 0.85,
                ex + 4.5,
                ey + ry * 1.12,
                ex,
                ey + ry * 1.12,
            );
            eb.cubic_to(
                ex - 4.5,
                ey + ry * 1.12,
                ex - 10.0,
                ey + ry * 0.85,
                ex - 9.8,
                ey - ry * 0.12,
            );
            eb.close();
            eb.finish()?
        } else {
            canvas::oval(ex - 10.0, ey - ry, ex + 10.0, ey + ry)?
        };
        cv.outlined(
            &eye_shape,
            Color::from_rgba8(255, 255, 255, 255),
            look.outline,
            1.5,
            head_t,
        );

        // 舔毛时视线大幅偏向左下方，紧紧盯住正在舔的大腿部位
        let (gx_mul, gy_mul) = if focused_down { (4.8, 4.4) } else { (3.2, 2.5) };
        let (px, py) = (ex + rig.gaze_x * gx_mul, ey + rig.gaze_y * gy_mul);
        let iris = canvas::oval(px - 8.4, py - 10.6 * open, px + 8.4, py + 10.6 * open)?;
        let iris_glow = canvas::oval(px - 5.6, py + 2.2 * open, px + 5.6, py + 8.6 * open);
        let pr = 4.9 * rig.pupil_scale;
        let pry = 7.6 * open * rig.pupil_scale.min(1.2);
        let pupil = canvas::oval(px - pr, py - pry, px + pr, py + pry)?;
        let gloss_big = canvas::oval(px - 4.4, py - 6.2 * open, px - 0.6, py - 2.2 * open)?;
        let gloss_small = canvas::oval(px + 2.0, py + 2.6 * open, px + 4.2, py + 4.8 * open)?;

        cv.clipped(&eye_shape, head_t, |layer| {
            layer.fill(&iris, look.eye, Transform::identity());
            if let Some(glow) = &iris_glow {
                layer.fill(
                    glow,
                    Color::from_rgba8(255, 255, 255, 64),
                    Transform::identity(),
                );
            }
            layer.fill(&pupil, pupil_color, Transform::identity());
            layer.fill(
                &gloss_big,
                Color::from_rgba8(255, 255, 255, 245),
                Transform::identity(),
            );
            layer.fill(
                &gloss_small,
                Color::from_rgba8(255, 255, 255, 185),
                Transform::identity(),
            );
        });

        let mut lash = PathBuilder::new();
        if focused_down {
            lash.move_to(ex - 10.2, ey - ry * 0.12);
            lash.quad_to(ex, ey - ry * 0.56, ex + 10.2, ey - ry * 0.18);
        } else {
            lash.move_to(ex - 9.8, ey - ry * 0.2);
            lash.quad_to(ex, ey - ry * 1.12, ex + 9.8, ey - ry * 0.2);
            lash.move_to(ex + dir * 9.6, ey - ry * 0.22);
            lash.line_to(ex + dir * 10.8, ey - ry * 0.42);
        }
        if let Some(lash) = lash.finish() {
            cv.stroke(&lash, look.outline, 2.3, head_t);
        }
    }

    // 软粉小鼻头 + 鼻尖微高光
    let nose = canvas::rounded_tri((129.5, 77.5), (138.5, 77.5), (134.0, 83.2), 2.1)?;
    cv.outlined(&nose, rgb(0xF0_8A_7E), look.outline, 1.7, head_t);
    if let Some(dot) = canvas::oval(131.5, 78.4, 134.0, 79.8) {
        cv.fill(&dot, Color::from_rgba8(255, 255, 255, 180), head_t);
    }

    // 粉色小舌头（圆润小巧，竖腿舔毛时向左下微卷贴近大腿毛）
    if rig.tongue_out > 0.05 {
        let lap = rig.lick_phase.sin() * 2.0;
        let reach = if focused_down {
            (5.0 + 3.4 * rig.tongue_out + lap * 0.45).max(2.5)
        } else {
            (5.5 + 4.0 * rig.tongue_out + lap * 0.5).max(2.5)
        };
        let lean_left = if focused_down { 8.0 } else { 4.0 };
        let tip_x = 129.5 - lean_left * rig.tongue_out + lap * 0.35;
        let tip_y = 87.0 + reach;
        let mut tb = PathBuilder::new();
        tb.move_to(129.2, 86.2);
        tb.cubic_to(
            125.0 - lean_left * 0.25,
            88.0 + reach * 0.5,
            tip_x - 3.6,
            tip_y,
            tip_x,
            tip_y,
        );
        tb.cubic_to(tip_x + 4.6, tip_y, 136.8, 88.5 + reach * 0.45, 136.8, 86.2);
        tb.close();
        if let Some(tongue) = tb.finish() {
            cv.outlined(&tongue, look.pink, look.outline, 1.5, head_t);
            let mut crease = PathBuilder::new();
            crease.move_to(133.0, 87.0);
            crease.quad_to(
                131.0 - lean_left * 0.2,
                87.0 + reach * 0.45,
                tip_x + 0.6,
                tip_y - 1.6,
            );
            if let Some(crease) = crease.finish() {
                cv.stroke(&crease, rgb(0xD8_6B_67), 1.1, head_t);
            }
        }
    }

    // 按情绪绘制嘴巴与面部特效
    match rig.emotion {
        Emotion::Panic => {
            // 惊恐张大的 O/波浪惊呼嘴 + 惊吓眉 + 头顶惊吓射线
            if let Some(open_mouth) = canvas::oval(127.5, 84.0, 140.5, 95.5) {
                cv.outlined(&open_mouth, rgb(0xC9_5B_5B), look.outline, 1.9, head_t);
            }
            let mut brows = PathBuilder::new();
            brows.move_to(108.0, 50.5);
            brows.line_to(121.0, 47.0);
            brows.move_to(160.0, 50.5);
            brows.line_to(147.0, 47.0);
            if let Some(brows) = brows.finish() {
                cv.stroke(&brows, look.outline, 2.0, head_t);
            }
            // 头顶四周惊吓电击射线
            let mut shock = PathBuilder::new();
            for (x0, y0, x1, y1) in [
                (82.0, 34.0, 72.0, 24.0),
                (176.0, 34.0, 186.0, 24.0),
                (129.0, 24.0, 129.0, 13.0),
            ] {
                shock.move_to(x0, y0);
                shock.line_to(x1, y1);
            }
            if let Some(shock) = shock.finish() {
                cv.stroke(&shock, rgb(0xF5_A6_23), 2.4, head_t);
            }
        }
        Emotion::Happy => {
            // 开心上扬大笑 ω 嘴
            let mut mb = PathBuilder::new();
            mb.move_to(134.0, 83.2);
            mb.quad_to(128.5, 92.2, 121.5, 85.5);
            mb.move_to(134.0, 83.2);
            mb.quad_to(139.5, 92.2, 146.5, 85.5);
            if let Some(mouth) = mb.finish() {
                cv.stroke(&mouth, look.outline, 1.9, head_t);
            }
        }
        Emotion::Neutral | Emotion::Curious | Emotion::Sleepy => {
            // 柔和 ω 微笑嘴
            let mut mb = PathBuilder::new();
            mb.move_to(134.0, 83.6);
            mb.quad_to(129.0, 91.0, 123.0, 86.2);
            mb.move_to(134.0, 83.6);
            mb.quad_to(139.0, 91.0, 145.0, 86.2);
            if let Some(mouth) = mb.finish() {
                cv.stroke(&mouth, look.outline, 1.8, head_t);
            }
        }
    }

    // 暖粉腮红
    let blush_mult = if rig.emotion == Emotion::Happy {
        1.35
    } else {
        1.0
    };
    let blush = rgba(
        0xF7_9A_94,
        (118.0 * rig.blush * blush_mult).clamp(0.0, 200.0) as u8,
    );
    for (l, r) in [(100.0, 113.0), (155.0, 168.0)] {
        if let Some(cheek) = canvas::oval(l, 76.0, r, 85.0) {
            cv.fill(&cheek, blush, head_t);
        }
    }

    // 左右各三根微弯胡须
    let mut wb = PathBuilder::new();
    for (x0, y0, x1, y1) in [
        (108.0, 79.5, 90.0, 75.5),
        (108.0, 83.5, 90.0, 83.5),
        (108.5, 87.5, 92.0, 91.0),
        (160.0, 79.5, 178.0, 75.5),
        (160.0, 83.5, 178.0, 83.5),
        (159.5, 87.5, 176.0, 91.0),
    ] {
        wb.move_to(x0, y0);
        wb.quad_to((x0 + x1) * 0.5, y0 - 1.8, x1, y1);
    }
    let whiskers = wb.finish()?;
    cv.stroke(&whiskers, rgba(0x47_30_22, 170), 1.25, head_t);
    Some(())
}

#[cfg(test)]
mod tests;

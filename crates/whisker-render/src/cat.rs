//! 默认猫的程序化骨骼画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。
//! 统一基于 `RigPose` 的 2D 骨骼关节绘制：连续脊椎包络躯干、两段式关节四肢（含肉垫与张开脚趾）、
//! 四节点蓬松尾巴、三层猫眼与动态舔毛小舌头。mod 换形象时改 Look 的配色，或另写一个 draw。
//! 子模块导航：躯干与四肢 `body`、品种毛色花纹 `coat`、头部与表情 `head`、道具与特效 `fx`、惊恐炸毛 `panic`、2.5D 错峰转身 `turn`。

use tiny_skia::{Color, Path, PathBuilder, Rect, Transform};
use whisker_core::depart::{DOOR_CAT_HIDDEN_PELVIS_X, DOOR_CLIP_X};
use whisker_core::pose::{Collar, Emotion, HEAD_CENTER, LandingSurface, Pose};
use whisker_core::rig::{LegRig, RigPose};
use whisker_core::stage_prop::{PropKind, PropLayer, PropPhase};

use crate::canvas::{self, Canvas};
use crate::frame::Frame;
use crate::stage_prop;

mod body;
mod coat;
mod fx;
mod head;
mod panic;
mod turn;
use body::{
    draw_articulated_paw, draw_far_legs_rig, draw_raised_thigh_stripes, draw_tail_rig,
    draw_torso_markings, leg_capsule_path, torso_envelope_path,
};
pub use coat::CoatPattern;
use fx::{draw_collar_rig, draw_ground_fx};
use head::draw_head_rig;
use panic::{draw_dart_fx, draw_panic_run_fx, draw_spiky_back_fur, draw_spiky_belly_fur};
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
    /// 品种毛色花纹模式（默认 `CoatPattern::Tabby`）。
    pub pattern: CoatPattern,
    /// 三花等双斑块品种的第二主斑色。
    pub patch: Color,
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
            pattern: CoatPattern::Tabby,
            patch: rgb(0xDC_86_34),
        }
    }
}

pub(crate) fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

pub(crate) fn rgba(hex: u32, alpha: u8) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

/// 保留 RGB 分量，替换颜色的 alpha 通道（0..=255）。
pub(crate) fn with_alpha(color: Color, alpha: u8) -> Color {
    let ch = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(ch(color.red()), ch(color.green()), ch(color.blue()), alpha)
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
    let active_prop = rig.effective_stage_prop();
    let is_depart = active_prop.is_some_and(|p| p.kind.is_depart());
    let has_mid_prop = active_prop.is_some_and(|p| p.kind.occupies(PropLayer::Mid));
    if rig.is_turning()
        && rig.hind_antenna <= 0.12
        && !has_mid_prop
        && !is_depart
        && rig.cover_eyes <= 0.05
        && rig.face_groom <= 0.05
        && rig.dizzy <= 0.05
    {
        return turn::draw_turning_cat(cv, &rig, look, origin);
    }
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
    let prop_t = base.post_translate(origin.0, origin.1);
    // 年龄成长整体缩放仅作用于猫自身（以脚底地面 y=150 为锚点），保持舞台道具 grounded 不错位。
    let cat_base = if (rig.physique.body_scale - 1.0).abs() > 1e-4 {
        let s = rig.physique.body_scale;
        Transform::from_translate(-(CANVAS as f32 * 0.5), -150.0)
            .post_scale(s, s)
            .post_translate(CANVAS as f32 * 0.5, 150.0)
            .post_concat(base)
    } else {
        base
    };

    // 0. 临时地面与落地扬尘（平时不显示，落地/狂奔时显现并柔和渐隐）与猫后舞台道具
    if rig.ground_alpha > 0.01 || rig.landing_dust > 0.01 {
        draw_ground_fx(cv, &rig, origin);
    }
    stage_prop::draw_layer(cv, &rig, look, prop_t, PropLayer::BehindCat)?;

    let draw_cat = |cv: &mut Canvas, origin: (f32, f32)| -> Option<()> {
        let body_t = cat_base.post_translate(origin.0, origin.1);

        // 0.5 汤姆猫式惊恐狂奔风火轮，或高拉长「窜（Dart）」速度线与拖尾扬尘
        if rig.panic_run > 0.08 {
            draw_panic_run_fx(cv, &rig, look, body_t);
        } else if rig.dart_intensity() > 0.08 {
            draw_dart_fx(cv, &rig, look, body_t);
        }

        // 1. 尾巴（四节点有机贝塞尔；炸毛时变成蓬松瓶刷尾）
        draw_tail_rig(cv, &rig, look, body_t)?;

        // 2. 远侧两条腿（前远=1, 后远=3）在躯干后面
        draw_far_legs_rig(cv, &rig, look, body_t)?;

        // 3. 有机脊椎包络躯干 + 近侧腿无缝融合（仅敲键盘/踩奶/捂眼/舔毛时前腿单独叠加在胸前）
        let torso = torso_envelope_path(&rig)?;
        let paws_over_prop = active_prop.is_some_and(|p| {
            matches!(p.kind, PropKind::DeskKeyboard | PropKind::Blanket) && rig.sit_blend > 0.35
        });
        let covering = rig.cover_eyes > 0.05;
        let face_grooming = rig.face_groom > 0.05 && !covering;
        let grooming = rig.hind_antenna > 0.12;
        let front_over_torso = paws_over_prop || covering || face_grooming;
        let front_near_path = leg_capsule_path(&rig.legs[0])?;
        let front_far_path = if grooming || paws_over_prop {
            Some(leg_capsule_path(&rig.legs[1])?)
        } else {
            None
        };
        let back_near_path = leg_capsule_path(&rig.legs[2])?;

        if let (true, Some(front_far_path)) = (grooming, &front_far_path) {
            // 舔毛时外侧撑地前腿（legs[1]）与躯干、高举大腿无缝融合，肩部更自然
            cv.outlined_union(
                &[&torso, &back_near_path, front_far_path],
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

        // 5. 中层舞台道具（在坐姿躯干与后爪之后、双前爪之下：小桌沿键盘/踩奶软垫）
        if paws_over_prop {
            draw_articulated_paw(cv, &rig.legs[2], look, body_t);
        }
        let mid_prop_t = base.post_translate(origin.0, origin.1);
        stage_prop::draw_layer(cv, &rig, look, mid_prop_t, PropLayer::Mid)?;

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
            } else if let (true, Some(front_far_path)) = (paws_over_prop, &front_far_path) {
                cv.outlined(front_far_path, look.fur, look.outline, LINE, body_t);
                draw_articulated_paw(cv, &rig.legs[1], look, body_t);
                cv.outlined(&front_near_path, look.fur, look.outline, LINE, body_t);
            }
            if !face_grooming {
                draw_articulated_paw(cv, &rig.legs[0], look, body_t);
            }
        }

        // 7. 近侧后腿补白袜、趾缝与肉垫（大腿已无缝融合进躯干；中层道具激活时已在步骤 5 绘制）
        if !paws_over_prop {
            draw_articulated_paw(cv, &rig.legs[2], look, body_t);
        }

        // 7.2 惊恐炸毛时背部与腹部竖起锯齿状毛刺
        if rig.fur_puff > 0.45 {
            draw_spiky_back_fur(cv, &rig, look, body_t);
        }
        if rig.fur_puff > 0.62 {
            draw_spiky_belly_fur(cv, &rig, look, body_t);
        }

        // 7.5 脖子上的装饰品/项圈（不渲染文字，纯精致饰品模型，可未来扩展更换）
        if rig.collar != Collar::None {
            draw_collar_rig(cv, &rig, look, body_t);
        }

        // 8. 头部（耳朵、软萌颊毛轮廓、三层猫眼、情绪表情、小鼻头、微笑/惊呼嘴与动态舌头）
        draw_head_rig(cv, &rig, look, cat_base, origin)?;
        Some(())
    };

    let hide_cat = is_depart && rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X;
    let depart_clip_rect = active_prop.and_then(|p| match p.kind {
        PropKind::Door if matches!(p.phase, PropPhase::Active(o) if o >= 0.35) => {
            let (cl, cr) = if rig.facing_scale >= 0.0 {
                (-40.0, DOOR_CLIP_X)
            } else {
                (CANVAS as f32 - DOOR_CLIP_X, CANVAS as f32 + 40.0)
            };
            Rect::from_ltrb(cl, -40.0, cr, CANVAS as f32 + 40.0)
        }
        PropKind::DepartBox => Rect::from_ltrb(-40.0, -40.0, CANVAS as f32 + 40.0, 148.0),
        PropKind::DepartBed => Rect::from_ltrb(-40.0, -40.0, CANVAS as f32 + 40.0, 152.0),
        _ => None,
    });
    if !hide_cat {
        if let Some(rect) = depart_clip_rect {
            let clip = PathBuilder::from_rect(rect);
            let mut ok = Some(());
            cv.clipped(
                &clip,
                Transform::from_translate(origin.0, origin.1),
                |layer| {
                    ok = draw_cat(layer, (0.0, 0.0));
                },
            );
            ok?;
        } else {
            draw_cat(cv, origin)?;
        }
    }

    // 9. 前景舞台道具（位于猫身之前，例如关门门扇与遮盖裁切缝的右门框）
    stage_prop::draw_layer(cv, &rig, look, prop_t, PropLayer::InFrontOfCat)?;
    Some(())
}

pub(crate) fn finite_rig(mut r: RigPose) -> RigPose {
    let d = RigPose::default();
    let fix = |v: f32, def: f32| if v.is_finite() { v } else { def };
    let fix2 = |a: [f32; 2], def: [f32; 2]| {
        [
            fix(a[0], def[0]).clamp(-512.0, 512.0),
            fix(a[1], def[1]).clamp(-512.0, 512.0),
        ]
    };
    let wrap_phase = |v: f32, def: f32| {
        let v = fix(v, def);
        let tau = std::f32::consts::TAU;
        if v.abs() >= tau { v % tau } else { v }
    };
    r.pelvis = fix2(r.pelvis, d.pelvis);
    r.chest = fix2(r.chest, d.chest);
    r.neck = fix2(r.neck, d.neck);
    r.head = fix2(r.head, d.head);
    r.head_tilt = fix(r.head_tilt, d.head_tilt).clamp(-180.0, 180.0);
    r.body_squash = fix(r.body_squash, d.body_squash).clamp(0.5, 1.5);
    r.torso_belly_drop = fix(r.torso_belly_drop, d.torso_belly_drop).clamp(-512.0, 512.0);
    r.torso_back_arch = fix(r.torso_back_arch, d.torso_back_arch).clamp(-512.0, 512.0);
    r.spine_stretch = fix(r.spine_stretch, d.spine_stretch).clamp(-0.35, 1.0);
    r.limb_stretch = fix(r.limb_stretch, d.limb_stretch).clamp(0.0, 1.0);
    r.neck_stretch = fix(r.neck_stretch, d.neck_stretch).clamp(0.0, 1.0);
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
    r.ear_l = fix(r.ear_l, d.ear_l).clamp(-90.0, 90.0);
    r.ear_r = fix(r.ear_r, d.ear_r).clamp(-90.0, 90.0);
    r.eye_open = fix(r.eye_open, d.eye_open).clamp(0.0, 1.0);
    r.eye_l = fix(r.eye_l, d.eye_l).clamp(0.0, 1.0);
    r.eye_r = fix(r.eye_r, d.eye_r).clamp(0.0, 1.0);
    r.brow_press = fix(r.brow_press, d.brow_press).clamp(-1.0, 1.0);
    r.brow_tilt = fix(r.brow_tilt, d.brow_tilt).clamp(-1.0, 1.0);
    r.lower_lid = fix(r.lower_lid, d.lower_lid).clamp(0.0, 1.0);
    r.gaze_x = fix(r.gaze_x, d.gaze_x).clamp(-1.0, 1.0);
    r.gaze_y = fix(r.gaze_y, d.gaze_y).clamp(-1.0, 1.0);
    r.blush = fix(r.blush, d.blush).clamp(0.0, 1.0);
    r.pupil_scale = fix(r.pupil_scale, d.pupil_scale).clamp(0.28, 1.4);
    r.tongue_out = fix(r.tongue_out, d.tongue_out).clamp(0.0, 1.0);
    r.mouth_open = fix(r.mouth_open, d.mouth_open).clamp(0.0, 1.0);
    r.lick_phase = wrap_phase(r.lick_phase, d.lick_phase);
    r.fur_puff = fix(r.fur_puff, d.fur_puff).clamp(0.0, 1.0);
    r.cover_eyes = fix(r.cover_eyes, d.cover_eyes).clamp(0.0, 1.0);
    r.cover_peek = fix(r.cover_peek, d.cover_peek).clamp(0.0, 1.0);
    r.face_groom = fix(r.face_groom, d.face_groom).clamp(0.0, 1.0);
    r.hind_antenna = fix(r.hind_antenna, d.hind_antenna).clamp(0.0, 1.0);
    r.dangle = fix(r.dangle, d.dangle).clamp(0.0, 1.0);
    r.ground_alpha = fix(r.ground_alpha, d.ground_alpha).clamp(0.0, 1.0);
    r.landing_dust = fix(r.landing_dust, d.landing_dust).clamp(0.0, 1.0);
    r.panic_run = fix(r.panic_run, d.panic_run).clamp(0.0, 1.0);
    r.dizzy = fix(r.dizzy, d.dizzy).clamp(0.0, 1.0);
    r.dizzy_phase = wrap_phase(r.dizzy_phase, d.dizzy_phase);
    r.facing_scale = if r.facing_scale.is_finite() {
        r.facing_scale.clamp(-1.0, 1.0)
    } else if r.flip {
        -1.0
    } else {
        1.0
    };
    r.head_yaw = fix(r.head_yaw, r.facing_scale).clamp(-1.0, 1.0);
    r.tail_yaw = fix(r.tail_yaw, r.facing_scale).clamp(-1.0, 1.0);
    let default_screen_gaze = if r.facing_scale < 0.0 && r.hind_antenna <= 0.15 {
        -r.gaze_x
    } else {
        r.gaze_x
    };
    r.gaze_screen_x = fix(r.gaze_screen_x, default_screen_gaze).clamp(-1.0, 1.0);
    r.stage_prop = r.stage_prop.map(|sp| sp.sanitized());
    r.physique = r.physique.sanitized();
    r
}

#[cfg(test)]
mod breed_tests;
#[cfg(test)]
mod expression_tests;
#[cfg(test)]
mod tests;

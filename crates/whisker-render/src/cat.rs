//! 默认猫的程序化骨骼画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。
//! 统一基于 `RigPose` 的 2D 骨骼关节绘制：连续脊椎包络躯干、两段式关节四肢（含肉垫与张开脚趾）、
//! 四节点蓬松尾巴、三层猫眼与动态舔毛小舌头。mod 换形象时改 Look 的配色，或另写一个 draw。
//! 子模块导航：画布与配色 `look`、躯干与四肢 `body`、品种毛色花纹 `coat`、头部与表情 `head`、道具与特效 `fx`、小配饰与头饰 `accessory`、惊恐炸毛 `panic`、2.5D 错峰转身 `turn`、姿态收拢 `sanitize`。

use tiny_skia::{Color, Path, PathBuilder, Rect, Transform};
use whisker_core::depart::{DOOR_CAT_HIDDEN_PELVIS_X, DOOR_CLIP_X};
use whisker_core::pose::{Collar, Emotion, HEAD_CENTER, LandingSurface, Pose};
use whisker_core::rig::{LegRig, RigPose};
use whisker_core::stage_prop::{PropKind, PropLayer, PropPhase};

use crate::canvas::{self, Canvas};
use crate::frame::Frame;
use crate::stage_prop;

mod accessory;
mod body;
mod coat;
mod fx;
mod head;
mod look;
mod panic;
mod sanitize;
mod turn;
pub use accessory::{
    ACCESSORIES, AccessoryKind, AccessorySet, AccessorySlot, EQUIPPABLE_ACCESSORIES,
};
use body::{
    draw_articulated_paw, draw_far_legs_rig, draw_raised_thigh_stripes, draw_tail_rig,
    draw_torso_markings, leg_capsule_path, torso_envelope_path,
};
pub use coat::CoatPattern;
pub use fx::{
    AmbientFxStyle, AmbientKind, BreezeLeafSpec, CelebrationFxSpec, CozyNestStyle, DewDropSpec,
    DuskCloudSpec, IdleTheaterKind, IdleTheaterSpec, LaserDotStyle, MilestoneBadgeSpec,
    MilestoneBadgeTier, MoodSparkKind, MoodSparkSpec, MorningSunSpec, NightLampSpec,
    PawprintPalette, PawprintsStyle, PounceDustStyle, RestCupSpec, RitualFxKind, RitualFxSpec,
    ScratchSparksStyle, StretchArcSpec, SunbathGlowStyle, WeatherFxKind, WeatherFxStyle,
    WindDownGlowMode, WindDownGlowSpec, draw_ambient_fx, draw_breeze_leaf, draw_celebration_fx,
    draw_cozy_nest_back, draw_cozy_nest_front, draw_dew_drop, draw_dusk_cloud, draw_idle_theater,
    draw_laser_dot, draw_milestone_badge, draw_mood_spark, draw_morning_sun, draw_night_lamp,
    draw_pawprints, draw_pounce_dust, draw_rest_cup, draw_ritual_fx, draw_scratch_sparks,
    draw_stretch_arc, draw_sunbath_glow, draw_weather_fx, draw_wind_down_glow,
};
use fx::{draw_collar_rig, draw_ground_fx};
use head::draw_head_rig;
pub use look::{CANVAS, Look};
pub(crate) use look::{LINE, PUPIL_RGBA, rgb, rgba, with_alpha};
use panic::{draw_dart_fx, draw_panic_run_fx, draw_spiky_back_fur, draw_spiky_belly_fur};
pub(crate) use sanitize::finite_rig;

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
        // 弹性 3/4 转身：横向最窄保持 78% 体积，绝不压成纸片一条线，并带轻微纵向弹跳
        let abs_s = rig.facing_scale.abs();
        let sign = if rig.facing_scale >= 0.0 { 1.0 } else { -1.0 };
        let sx = sign * (0.78 + 0.22 * abs_s);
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

        // 3. 有机脊椎包络躯干 + 近侧腿无缝融合（仅敲键盘/踩奶/吃猫条/捂眼/舔毛时前腿单独分层叠加）
        let torso = torso_envelope_path(&rig)?;
        let paws_over_prop = active_prop.is_some_and(|p| {
            matches!(p.kind, PropKind::DeskKeyboard | PropKind::Blanket) && rig.sit_blend > 0.35
        });
        let holding_treat_tube =
            active_prop.is_some_and(|p| p.kind == PropKind::TreatTube) && rig.sit_blend > 0.35;
        let covering = rig.cover_eyes > 0.05;
        let face_grooming = rig.face_groom > 0.05 && !covering;
        let grooming = rig.hind_antenna > 0.12;
        let front_over_torso = paws_over_prop || holding_treat_tube || covering || face_grooming;
        let front_near_path = leg_capsule_path(&rig.legs[0])?;
        let front_far_path = if grooming || paws_over_prop || holding_treat_tube {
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

        // 6. 前腿与白袜：舔毛时 legs[1] 已融合进躯干只需补白袜；敲键盘/踩奶时双前爪搭在道具上；吃猫条时远爪在猫条后侧扒住，近爪留到前景猫条之后覆盖抱住
        if !covering {
            if grooming {
                draw_articulated_paw(cv, &rig.legs[1], look, body_t);
                cv.outlined(&front_near_path, look.fur, look.outline, LINE, body_t);
            } else if let (true, Some(front_far_path)) = (paws_over_prop, &front_far_path) {
                cv.outlined(front_far_path, look.fur, look.outline, LINE, body_t);
                draw_articulated_paw(cv, &rig.legs[1], look, body_t);
                cv.outlined(&front_near_path, look.fur, look.outline, LINE, body_t);
            } else if let (true, Some(front_far_path)) = (holding_treat_tube, &front_far_path) {
                cv.outlined(front_far_path, look.far, look.outline, LINE, body_t);
                draw_articulated_paw(cv, &rig.legs[1], look, body_t);
            }
            if !face_grooming && !holding_treat_tube {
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

        // 7.5 脖子上的装饰品/项圈与颈部小配饰（佩戴厚围巾时软遮挡默认项圈，摘下自动恢复）
        if rig.collar != Collar::None && !look.accessories.hides_collar() {
            draw_collar_rig(cv, &rig, look, body_t);
        }
        if look.accessories.has_neck() {
            accessory::draw_neck_accessory(cv, &rig, look, body_t);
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
        PropKind::PeekBox => Rect::from_ltrb(44.0, -40.0, 148.0, 154.0),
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

    // 9. 前景舞台道具（位于猫身之前，例如关门门扇、猫条与遮盖裁切缝的右门框）
    stage_prop::draw_layer(cv, &rig, look, prop_t, PropLayer::InFrontOfCat)?;

    // 9.5 吃猫条时近侧前爪覆在猫条前下侧，与远侧前爪一起形成双爪扒着猫条吃的动作
    if !hide_cat
        && rig.cover_eyes <= 0.05
        && rig.sit_blend > 0.35
        && active_prop.is_some_and(|p| p.kind == PropKind::TreatTube)
    {
        let body_t = cat_base.post_translate(origin.0, origin.1);
        if let Some(front_near_path) = leg_capsule_path(&rig.legs[0]) {
            cv.outlined(&front_near_path, look.fur, look.outline, LINE, body_t);
            draw_articulated_paw(cv, &rig.legs[0], look, body_t);
        }
    }
    Some(())
}

#[cfg(test)]
mod breed_tests;
#[cfg(test)]
mod expression_tests;
#[cfg(test)]
mod tests;

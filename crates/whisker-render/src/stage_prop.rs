//! 统一舞台道具渲染器：按 `BehindCat` / `Mid` / `InFrontOfCat` 三层绘制日常道具、互动道具与开箱道具。
//! 子模块导航：踩奶软垫 `blanket`、退出小木门 `door`、猫窝与纸箱退场 `depart_themes`、互动扩展道具 `interactive`、敲键盘桌台 `keyboard`、钻纸箱躲猫猫 `peek_box`、零食投喂 `treat`、滚动毛线球 `yarn_roll`。

mod blanket;
mod depart_themes;
mod door;
mod interactive;
mod keyboard;
mod peek_box;
mod treat;
mod yarn_roll;

pub use yarn_roll::{RollingYarnStyle, draw_rolling_yarn_ball};

use tiny_skia::Transform;
use whisker_core::{
    onboard::{OnboardVisual, PackageVisual},
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    stage_prop::{PropKind, PropLayer, PropPhase, StageProp},
};

use crate::{
    canvas::{self, Canvas},
    cat::{LINE, Look, rgb},
    props,
    text::Font,
};

/// 按统一 `PropLayer` 绘制 `rig` 当前携带的日常/退场舞台道具。
pub fn draw_layer(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let Some(prop) = rig.effective_stage_prop() else {
        return Some(());
    };
    draw_stage_prop(cv, prop, rig, look, body_t, layer)
}

/// 在指定 `Transform` 下绘制猫窝（供 2.5D 转身渲染按偏航连续平移复用）。
pub fn draw_nest_at(cv: &mut Canvas, look: &Look, phase: PropPhase, t: Transform) -> Option<()> {
    draw_nest(cv, look, phase, t)
}

/// 按统一 `PropLayer` 绘制开箱道具（包裹、铭牌与后腿星芒信号）。
pub fn draw_onboard_layer(
    cv: &mut Canvas,
    look: &Look,
    rig: &RigPose,
    onboard: &OnboardVisual,
    font: Option<&Font>,
    layer: PropLayer,
) {
    match layer {
        PropLayer::BehindCat => {
            if let Some(pkg) = &onboard.package
                && !pkg.in_front_of_cat
            {
                draw_package(cv, look, pkg, font);
            }
        }
        PropLayer::Mid => {}
        PropLayer::InFrontOfCat => {
            if let Some(pkg) = &onboard.package
                && pkg.in_front_of_cat
            {
                draw_package(cv, look, pkg, font);
            }
            if let Some(tag) = &onboard.tag {
                let t = props::Tag {
                    engrave: tag.engrave,
                    tilt: tag.tilt,
                    erase: tag.erase,
                    dimmed: tag.dimmed,
                    caret_on: tag.caret_on,
                };
                props::draw_tag(cv, look, t, &tag.name, font, (SCENE_SIZE.0 / 2.0, 52.0));
            }
            if let Some(call) = &onboard.call {
                let star_origin = if rig.hind_antenna > 0.05 {
                    let tip = rig.antenna_paw_tip((0.0, CAT_TOP));
                    (tip.0, tip.1 - 2.0)
                } else {
                    (rig.head_in_canvas().0, CAT_TOP + 22.0)
                };
                props::draw_antenna_star(
                    cv,
                    look,
                    star_origin,
                    call.phase,
                    call.signal,
                    call.calling,
                );
                props::draw_waves(
                    cv,
                    (star_origin.0, star_origin.1 - 4.0),
                    call.phase,
                    call.signal,
                );
            }
        }
    }
}

fn draw_package(cv: &mut Canvas, look: &Look, pkg: &PackageVisual, font: Option<&Font>) {
    let p = props::Package {
        lift: pkg.lift * 96.0,
        squash: pkg.squash,
        tilt: pkg.tilt,
        open: pkg.open,
        dust: pkg.dust,
    };
    let label = pkg
        .show_label
        .then_some(font)
        .flatten()
        .map(|f| (f, "喵星寄"));
    let note = pkg.note.as_deref().zip(font).map(|(text, f)| (f, text));
    // 第三幕背景盒子（猫后偏左放置）适度缩放到 0.80 并按含翻板的完整宽度钳制横坐标，
    // 确保盒子与翻板在 192×288 画布内完整显示，左侧与底部均零裁切。
    let scale = if !pkg.in_front_of_cat && pkg.offset_x.abs() > 1.0 {
        0.80
    } else {
        1.0
    };
    let open = if pkg.open.is_finite() {
        pkg.open.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let scaled_half_w = (69.0 + 21.0 * open) * scale;
    let max_shift = (SCENE_SIZE.0 * 0.5 - 3.0 - scaled_half_w).max(0.0);
    let offset_x = if pkg.offset_x.is_finite() {
        pkg.offset_x.clamp(-max_shift, max_shift)
    } else {
        0.0
    };
    props::draw_package_scaled(cv, look, p, label, note, (offset_x, CAT_TOP), scale);
}

fn draw_stage_prop(
    cv: &mut Canvas,
    prop: StageProp,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let prop = prop.sanitized();
    if prop.phase.presence() <= 0.005 {
        return Some(());
    }
    match (prop.kind, layer) {
        (PropKind::Nest, PropLayer::BehindCat) => draw_nest(cv, look, prop.phase, body_t),
        (PropKind::DeskKeyboard, PropLayer::Mid) if rig.sit_blend > 0.35 => {
            keyboard::draw_desk_keyboard(cv, rig, look, prop.phase, body_t)
        }
        (PropKind::DeskKeyboard, PropLayer::BehindCat) if rig.sit_blend <= 0.35 => {
            keyboard::draw_desk_keyboard(cv, rig, look, prop.phase, body_t)
        }
        (PropKind::Blanket, PropLayer::Mid) if rig.sit_blend > 0.35 => {
            blanket::draw_blanket(cv, rig, look, prop.phase, body_t)
        }
        (PropKind::Blanket, PropLayer::BehindCat) if rig.sit_blend <= 0.35 => {
            blanket::draw_blanket(cv, rig, look, prop.phase, body_t)
        }
        (PropKind::Door, _) => door::draw_door(cv, rig, look, prop.phase, body_t, layer),
        (PropKind::DepartBed, _) => {
            depart_themes::draw_depart_bed(cv, rig, look, prop.phase, body_t, layer)
        }
        (PropKind::DepartBox, _) => {
            depart_themes::draw_depart_box(cv, rig, look, prop.phase, body_t, layer)
        }
        (PropKind::FoodBowl, _) => interactive::draw_food_bowl(cv, look, prop.phase, body_t, layer),
        (PropKind::WaterBowl, _) => {
            interactive::draw_water_bowl(cv, look, prop.phase, body_t, layer)
        }
        (PropKind::YarnBall, _) => interactive::draw_yarn_ball(cv, look, prop.phase, body_t, layer),
        (PropKind::ScratchPost, _) => {
            interactive::draw_scratch_post(cv, look, prop.phase, body_t, layer)
        }
        (PropKind::PeekBox, _) => peek_box::draw_peek_box(cv, look, prop.phase, body_t, layer),
        (PropKind::TreatFish, _) => treat::draw_treat_fish(cv, look, prop.phase, body_t, layer),
        (PropKind::TreatTube, _) => treat::draw_treat_tube(cv, look, prop.phase, body_t, layer),
        _ => Some(()),
    }
}

fn smoothstep(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 入场/退场时的底部锚点缩放弹出变换。
pub(super) fn pop_transform(
    base: Transform,
    anchor: (f32, f32),
    phase: PropPhase,
    drop_px: f32,
) -> Transform {
    let raw = phase.presence();
    if raw >= 0.999 {
        return base;
    }
    let s = smoothstep(raw);
    let sx = 0.68 + 0.32 * s;
    let sy = 0.22 + 0.78 * s;
    let dy = (1.0 - s) * drop_px;
    Transform::from_translate(-anchor.0, -anchor.1)
        .post_scale(sx, sy)
        .post_translate(anchor.0, anchor.1 + dy)
        .post_concat(base)
}

/// 软边猫窝（支持入场展开与退场收拢）。
fn draw_nest(cv: &mut Canvas, look: &Look, phase: PropPhase, body_t: Transform) -> Option<()> {
    let t = pop_transform(body_t, (103.0, 148.0), phase, 8.0);
    let rim = canvas::oval(28.0, 118.0, 178.0, 158.0)?;
    let inner = canvas::oval(38.0, 125.0, 168.0, 152.0)?;
    let cushion = canvas::oval(48.0, 130.0, 158.0, 148.0);
    cv.outlined(&rim, rgb(0xD8_85_80), look.outline, LINE, t);
    cv.fill(&inner, rgb(0xF1_B4_AE), t);
    if let Some(c) = &cushion {
        cv.fill(c, rgb(0xF9_CF_CA), t);
    }
    Some(())
}

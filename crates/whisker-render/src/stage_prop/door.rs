//! 退出演出小木门道具渲染：外框与暖色门内景画在 `BehindCat`，门扇与右门框压在 `InFrontOfCat` 遮住裁切缝。

use tiny_skia::{PathBuilder, Transform};
use whisker_core::{
    depart::DOOR_CAT_HIDDEN_PELVIS_X,
    rig::RigPose,
    stage_prop::{PropLayer, PropPhase},
};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

use super::pop_transform;

const FRAME_L: f32 = 122.0;
const FRAME_R: f32 = 172.0;
const FRAME_T: f32 = 18.0;
const FRAME_B: f32 = 152.0;
const OPEN_L: f32 = 128.0;
const OPEN_R: f32 = 166.0;
const OPEN_T: f32 = 24.0;
const OPEN_B: f32 = 150.0;

/// 绘制小木门在指定渲染层的内容。
pub(super) fn draw_door(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
    layer: PropLayer,
) -> Option<()> {
    let t = pop_transform(body_t, (147.0, FRAME_B), phase, 14.0);
    let cat_inside = rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X;
    let open = phase.param().clamp(0.0, 1.0);
    // 门刚弹出且猫还在门外时，把关闭/微开的门扇画在猫背后，避免门板切过猫脸。
    let leaf_in_front = cat_inside || open >= 0.35;

    match layer {
        PropLayer::BehindCat => {
            draw_frame_and_interior(cv, look, t)?;
            if !leaf_in_front {
                draw_door_leaf(cv, look, open, t);
            }
            Some(())
        }
        PropLayer::InFrontOfCat => {
            if leaf_in_front {
                draw_right_jamb(cv, look, t);
                draw_door_leaf(cv, look, open, t);
            }
            Some(())
        }
        PropLayer::Mid => Some(()),
    }
}

fn draw_frame_and_interior(cv: &mut Canvas, look: &Look, t: Transform) -> Option<()> {
    // 门底投影
    if let Some(shadow) = canvas::oval(FRAME_L - 6.0, FRAME_B - 4.0, FRAME_R + 6.0, FRAME_B + 7.0) {
        cv.fill(&shadow, rgba(0x2A_20_1A, 48), t);
    }
    // 门外框（暖胡桃木）
    let outer = canvas::rounded_rect(FRAME_L, FRAME_T, FRAME_R, FRAME_B, 5.0)?;
    cv.outlined(&outer, rgb(0x8D_5A_36), look.outline, 2.2, t);
    // 门框内缘暖色高光
    let inner_rim = canvas::rounded_rect(FRAME_L + 3.0, FRAME_T + 3.0, FRAME_R - 3.0, FRAME_B, 3.0);
    if let Some(ir) = inner_rim {
        cv.fill(&ir, rgb(0xA9_70_46), t);
    }
    // 门洞深暖色室内背景 + 柔和小夜灯光晕
    let hole = canvas::rounded_rect(OPEN_L, OPEN_T, OPEN_R, OPEN_B, 2.5)?;
    cv.fill(&hole, rgb(0x3B_26_1E), t);
    cv.clipped(&hole, t, |layer| {
        if let Some(glow) = canvas::oval(OPEN_L + 4.0, OPEN_T + 12.0, OPEN_R + 10.0, OPEN_B + 14.0)
        {
            layer.fill(&glow, rgba(0xF6_B9_63, 72), Transform::identity());
        }
        if let Some(floor) = canvas::rounded_rect(OPEN_L, OPEN_B - 14.0, OPEN_R, OPEN_B, 0.0) {
            layer.fill(&floor, rgba(0x6E_47_2F, 130), Transform::identity());
        }
    });
    // 顶部与底部门槛木条
    if let Some(sill) = canvas::rounded_rect(
        FRAME_L - 4.0,
        FRAME_B - 4.5,
        FRAME_R + 4.0,
        FRAME_B + 1.5,
        2.0,
    ) {
        cv.outlined(&sill, rgb(0x7A_4B_2B), look.outline, 1.8, t);
    }
    Some(())
}

/// 压在裁切缝 `x = 166` 之上的右侧前门框，防止猫钻入门内时出现生硬切边。
fn draw_right_jamb(cv: &mut Canvas, look: &Look, t: Transform) {
    if let Some(jamb) =
        canvas::rounded_rect(OPEN_R - 1.5, FRAME_T + 1.0, FRAME_R, FRAME_B - 2.0, 2.0)
    {
        cv.outlined(&jamb, rgb(0x8D_5A_36), look.outline, 2.0, t);
    }
}

/// 以右侧合页（`x = OPEN_R`）为轴向外/向右旋转的木门扇（`open = 0` 关闭，`open = 1` 敞开）。
fn draw_door_leaf(cv: &mut Canvas, look: &Look, open: f32, t: Transform) {
    let theta = open.clamp(0.0, 1.0) * std::f32::consts::PI * 0.68;
    let width = OPEN_R - OPEN_L;
    let edge_x = OPEN_R - width * theta.cos();
    let flare = theta.sin() * 5.2;
    let (top_y, bot_y) = (OPEN_T - flare * 0.7, OPEN_B + flare * 0.45);

    let mut pb = PathBuilder::new();
    pb.move_to(OPEN_R, OPEN_T);
    pb.line_to(edge_x, top_y);
    pb.line_to(edge_x, bot_y);
    pb.line_to(OPEN_R, OPEN_B);
    pb.close();
    let Some(panel) = pb.finish() else {
        return;
    };
    let fill = if theta.cos() >= 0.0 {
        rgb(0xC9_8B_55)
    } else {
        rgb(0xB3_76_43)
    };
    cv.outlined(&panel, fill, look.outline, 2.0, t);

    // 门板上下嵌板装饰线与木纹（仅门扇投影宽度足够时绘制，避免窄成一条线时糊掉）
    let span = (edge_x - OPEN_R).abs();
    if span > 10.0 {
        for (v0, v1) in [(0.12f32, 0.44f32), (0.56f32, 0.88f32)] {
            let mut inset = PathBuilder::new();
            let u0 = 0.18;
            let u1 = 0.82;
            let pt = |u: f32, v: f32| {
                let x = OPEN_R + (edge_x - OPEN_R) * u;
                let yt = OPEN_T + (top_y - OPEN_T) * u;
                let yb = OPEN_B + (bot_y - OPEN_B) * u;
                (x, yt + (yb - yt) * v)
            };
            let (x0, y0) = pt(u0, v0);
            let (x1, y1) = pt(u1, v0);
            let (x2, y2) = pt(u1, v1);
            let (x3, y3) = pt(u0, v1);
            inset.move_to(x0, y0);
            inset.line_to(x1, y1);
            inset.line_to(x2, y2);
            inset.line_to(x3, y3);
            inset.close();
            if let Some(ip) = inset.finish() {
                cv.stroke(&ip, rgba(0x6E_42_22, 145), 1.3, t);
            }
        }
    }

    // 黄铜小圆门把手
    let ku = 0.80;
    let kx = OPEN_R + (edge_x - OPEN_R) * ku;
    let ky_t = OPEN_T + (top_y - OPEN_T) * ku;
    let ky_b = OPEN_B + (bot_y - OPEN_B) * ku;
    let ky = (ky_t + ky_b) * 0.52;
    if let Some(knob) = PathBuilder::from_circle(kx, ky, 2.6) {
        cv.outlined(&knob, rgb(0xF6_C4_53), look.outline, 1.4, t);
    }
}

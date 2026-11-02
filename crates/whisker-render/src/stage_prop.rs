//! 统一舞台道具渲染器：按 `BehindCat` / `Mid` / `InFrontOfCat` 三层绘制日常道具、互动道具与开箱道具。
//! 子模块导航：踩奶软垫 `blanket`、退出小木门 `door`、猫窝与纸箱退场 `depart_themes`、互动扩展道具 `interactive`。

mod blanket;
mod depart_themes;
mod door;
mod interactive;

use tiny_skia::{Color, Path, PathBuilder, Transform};
use whisker_core::{
    onboard::{OnboardVisual, PackageVisual},
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    stage_prop::{PropKind, PropLayer, PropPhase, StageProp},
};

use crate::{
    canvas::{self, Canvas},
    cat::{LINE, Look, rgb, rgba},
    props,
    text::Font,
};

/// 透视四边形（顺时针或四角约定：左上、右上、左下、右下），用于双线性映射键帽与桌沿。
#[derive(Clone, Copy)]
struct Quad {
    tl: [f32; 2],
    tr: [f32; 2],
    bl: [f32; 2],
    br: [f32; 2],
}

impl Quad {
    fn pt(self, u: f32, v: f32) -> [f32; 2] {
        let top_x = self.tl[0] + (self.tr[0] - self.tl[0]) * u;
        let top_y = self.tl[1] + (self.tr[1] - self.tl[1]) * u;
        let bot_x = self.bl[0] + (self.br[0] - self.bl[0]) * u;
        let bot_y = self.bl[1] + (self.br[1] - self.bl[1]) * u;
        [top_x + (bot_x - top_x) * v, top_y + (bot_y - top_y) * v]
    }

    fn sub(self, u0: f32, v0: f32, u1: f32, v1: f32) -> Quad {
        Quad {
            tl: self.pt(u0, v0),
            tr: self.pt(u1, v0),
            bl: self.pt(u0, v1),
            br: self.pt(u1, v1),
        }
    }

    fn shifted_y(self, dy: f32) -> Quad {
        Quad {
            tl: [self.tl[0], self.tl[1] + dy],
            tr: [self.tr[0], self.tr[1] + dy],
            bl: [self.bl[0], self.bl[1] + dy],
            br: [self.br[0], self.br[1] + dy],
        }
    }

    fn center(self) -> [f32; 2] {
        self.pt(0.5, 0.5)
    }

    fn path(self) -> Option<Path> {
        let mut pb = PathBuilder::new();
        pb.move_to(self.tl[0], self.tl[1]);
        pb.line_to(self.tr[0], self.tr[1]);
        pb.line_to(self.br[0], self.br[1]);
        pb.line_to(self.bl[0], self.bl[1]);
        pb.close();
        pb.finish()
    }
}

/// 单个键帽的配色语义。
#[derive(Clone, Copy)]
enum KeyTone {
    Alpha,
    Modifier,
    Accent,
    Enter,
}

/// 4 排错位紧凑键盘布局（每排宽度总和均为 10.0 单位，兼顾错位辨识度与 192×192 像素清晰度）。
const KEY_ROWS: [&[(f32, KeyTone)]; 4] = [
    &[
        (1.05, KeyTone::Accent),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (1.35, KeyTone::Modifier),
    ],
    &[
        (1.35, KeyTone::Modifier),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (1.05, KeyTone::Modifier),
    ],
    &[
        (1.65, KeyTone::Modifier),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (1.70, KeyTone::Enter),
    ],
    &[
        (1.25, KeyTone::Modifier),
        (1.15, KeyTone::Modifier),
        (4.10, KeyTone::Alpha),
        (1.15, KeyTone::Modifier),
        (1.15, KeyTone::Modifier),
        (1.20, KeyTone::Modifier),
    ],
];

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
            draw_desk_keyboard(cv, rig, look, prop.phase, body_t)
        }
        (PropKind::DeskKeyboard, PropLayer::BehindCat) if rig.sit_blend <= 0.35 => {
            draw_desk_keyboard(cv, rig, look, prop.phase, body_t)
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

/// 敲键盘道具：倾斜透视木质小桌沿 + 4 排错位键帽机械键盘（含空格、强调键与双爪拍击高亮）。
fn draw_desk_keyboard(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    phase: PropPhase,
    body_t: Transform,
) -> Option<()> {
    let t = pop_transform(body_t, (136.0, 152.0), phase, 14.0);
    let active = matches!(phase, PropPhase::Active(_));

    // 柔和落地接触影
    if let Some(shadow) = canvas::oval(88.0, 150.0, 186.0, 161.0) {
        cv.fill(&shadow, rgba(0x2A_20_1A, 46), t);
    }

    // 倾斜透视桌面（左略近右略高，整体稳稳落在 192×192 画布内）
    let desk = Quad {
        tl: [86.0, 122.0],
        tr: [176.0, 118.0],
        bl: [94.0, 152.0],
        br: [186.0, 147.0],
    };
    let bevel_h = 6.2;
    let front_edge = Quad {
        tl: desk.bl,
        tr: desk.br,
        bl: [desk.bl[0] + 0.8, desk.bl[1] + bevel_h],
        br: [desk.br[0] - 0.5, desk.br[1] + bevel_h],
    };
    let left_edge = Quad {
        tl: desk.tl,
        tr: desk.bl,
        bl: [desk.tl[0] + 0.8, desk.tl[1] + bevel_h * 0.78],
        br: front_edge.bl,
    };

    if let Some(p) = left_edge.path() {
        cv.outlined(&p, rgb(0xB9_8A_58), look.outline, 1.9, t);
    }
    if let Some(p) = front_edge.path() {
        cv.outlined(&p, rgb(0xC9_9B_68), look.outline, 1.9, t);
    }
    let top_path = desk.path()?;
    cv.outlined(&top_path, rgb(0xE8_C5_98), look.outline, 2.2, t);

    // 桌沿高光条与细木纹
    let mut grain = PathBuilder::new();
    for (u0, v0, u1, v1) in [(0.04, 0.90, 0.96, 0.90), (0.08, 0.08, 0.34, 0.08)] {
        let a = desk.pt(u0, v0);
        let b = desk.pt(u1, v1);
        grain.move_to(a[0], a[1]);
        grain.line_to(b[0], b[1]);
    }
    if let Some(g) = grain.finish() {
        cv.stroke(&g, rgba(0xFF_F1_DA, 150), 1.3, t);
    }

    // 键盘底壳（带前侧厚度与凹陷定位板）
    let kb = desk.sub(0.06, 0.11, 0.94, 0.85);
    let kb_h = 3.2;
    let kb_front = Quad {
        tl: kb.bl,
        tr: kb.br,
        bl: [kb.bl[0], kb.bl[1] + kb_h],
        br: [kb.br[0], kb.br[1] + kb_h],
    };
    if let Some(p) = kb_front.path() {
        cv.outlined(&p, rgb(0x33_41_55), look.outline, 1.6, t);
    }
    if let Some(p) = kb.path() {
        cv.outlined(&p, rgb(0x47_55_69), look.outline, 1.8, t);
    }
    let plate = kb.sub(0.035, 0.08, 0.965, 0.90);
    if let Some(p) = plate.path() {
        cv.fill(&p, rgb(0x1E_29_3B), t);
    }

    // 根据近/远前爪高度计算实时按压强度（0=抬起，1=拍下）
    let near_paw = rig.legs[0].paw;
    let far_paw = rig.legs[1].paw;
    let near_press = if active {
        ((near_paw[1] - 133.2) / 4.2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let far_press = if active {
        ((far_paw[1] - 129.8) / 4.2).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let rows = KEY_ROWS.len() as f32;
    let v_gap = 0.055;
    let row_h = (1.0 - v_gap * (rows + 1.0)) / rows;
    for (ri, row) in KEY_ROWS.iter().enumerate() {
        let v0 = v_gap + ri as f32 * (row_h + v_gap);
        let v1 = v0 + row_h;
        let total: f32 = row.iter().map(|(w, _)| *w).sum();
        let mut cursor = 0.0;
        let u_gap = 0.011;
        for &(w, tone) in *row {
            let u0 = cursor / total + u_gap * 0.5;
            let u1 = (cursor + w) / total - u_gap * 0.5;
            cursor += w;
            let key_q = plate.sub(u0, v0, u1, v1);
            let kc = key_q.center();
            let hit_near = paw_hit(kc, near_paw, near_press);
            let hit_far = paw_hit(kc, far_paw, far_press);
            let hit = hit_near.max(hit_far);
            let drawn = if hit > 0.05 {
                key_q.shifted_y(1.15 * hit)
            } else {
                key_q
            };
            let fill = key_color(tone, hit_near, hit_far);
            if let Some(p) = drawn.path() {
                cv.fill(&p, fill, t);
            }
            // 键帽顶沿细高光，突出 4 排立体层次
            let mut hi = PathBuilder::new();
            let a = drawn.pt(0.12, 0.16);
            let b = drawn.pt(0.88, 0.16);
            hi.move_to(a[0], a[1]);
            hi.line_to(b[0], b[1]);
            if let Some(hp) = hi.finish() {
                cv.stroke(
                    &hp,
                    rgba(0xFF_FF_FF, if hit > 0.3 { 200 } else { 115 }),
                    0.7,
                    t,
                );
            }
        }
    }
    Some(())
}

fn paw_hit(key_center: [f32; 2], paw: [f32; 2], press: f32) -> f32 {
    if press <= 0.05 {
        return 0.0;
    }
    let dx = key_center[0] - paw[0];
    let dy = (key_center[1] - (paw[1] + 2.0)) * 1.45;
    let dist = (dx * dx + dy * dy).sqrt();
    let falloff = (1.0 - dist / 14.5).clamp(0.0, 1.0);
    falloff * press
}

fn key_color(tone: KeyTone, hit_near: f32, hit_far: f32) -> Color {
    let base = match tone {
        KeyTone::Alpha => rgb(0xF8_FA_FC),
        KeyTone::Modifier => rgb(0xCB_D5_E1),
        KeyTone::Accent => rgb(0xFB_71_85),
        KeyTone::Enter => rgb(0xF5_9E_0B),
    };
    let hit = hit_near.max(hit_far);
    if hit <= 0.05 {
        return base;
    }
    let glow = if hit_near >= hit_far {
        rgb(0xFD_E6_8A)
    } else {
        rgb(0xBA_E6_FD)
    };
    mix_color(base, glow, (hit * 0.85).clamp(0.0, 0.9))
}

fn mix_color(a: Color, b: Color, k: f32) -> Color {
    let lerp = |x: f32, y: f32| (x + (y - x) * k).clamp(0.0, 1.0);
    Color::from_rgba(
        lerp(a.red(), b.red()),
        lerp(a.green(), b.green()),
        lerp(a.blue(), b.blue()),
        lerp(a.alpha(), b.alpha()),
    )
    .unwrap_or(a)
}

//! 默认猫的程序化画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。
//! 三种大形态：站、坐、趴。形状全靠常量与 Pose 参数，mod 换形象时改 Look 的配色，或另写一个 draw。

use tiny_skia::{Color, PathBuilder, Transform};
use whisker_core::pose::{BodyMode, HEAD_CENTER, Pose, Prop};

use crate::canvas::{self, Canvas};
use crate::frame::Frame;

/// 逻辑画布边长。
pub const CANVAS: u32 = 192;

/// 三种形态各自的头部中心。脸的部件都相对站姿的头部中心定义，其他形态整体平移过去。
const HEAD_AT: [(f32, f32); 3] = [(129.0, 69.0), (126.0, 58.0), (142.0, 88.0)];
/// 脖子支点，头的偏移与倾斜绕它转。
const NECK: (f32, f32) = (118.0, 92.0);
/// 站姿身体的中心与脚底线，压扁拉长绕它们算。
const BODY_PIVOT: (f32, f32) = (88.0, 150.0);
const GROUND: f32 = 150.0;
/// 描边线宽，逻辑像素。
const LINE: f32 = 3.0;
/// 站姿四条腿的根部横坐标，顺序与 `Pose::leg_dx` 一致：前左、前右、后左、后右。
const LEG_X: [f32; 4] = [104.0, 99.0, 58.0, 72.0];
const LEG_W: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fur: Color,
    pub stripe: Color,
    /// 远侧两条腿的毛色，比主体深一档。
    pub far: Color,
    pub cream: Color,
    pub outline: Color,
    pub pink: Color,
    pub eye: Color,
    pub blush: Color,
}

impl Default for Look {
    fn default() -> Self {
        Self::orange()
    }
}

impl Look {
    /// 橘猫。
    pub fn orange() -> Look {
        Look {
            fur: rgb(0xF7_B0_55),
            stripe: rgb(0xDD_8A_3A),
            far: rgb(0xE3_9A_48),
            cream: rgb(0xFF_EB_CB),
            outline: rgb(0x4A_33_24),
            pink: rgb(0xF4_9E_96),
            eye: rgb(0x3B_2A_1E),
            blush: rgb(0xF7_A0_9A),
        }
    }
}

fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

fn rgba(hex: u32, alpha: u8) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

/// 按姿态画一只猫，返回像素尺寸的帧。缩放不是正数时按 1 处理。
pub fn render(pose: &Pose, look: &Look, scale: f32) -> Option<Frame> {
    let mut cv = Canvas::new(CANVAS, CANVAS, scale)?;
    draw(&mut cv, pose, look)?;
    Some(cv.into_frame())
}

/// 把猫画到画布的 `(origin_x, origin_y)` 处，占 192×192 的逻辑区域。
/// 几何常量若拼不出合法路径就返回 None，这一帧留空。
pub fn draw_at(cv: &mut Canvas, pose: &Pose, look: &Look, origin: (f32, f32)) -> Option<()> {
    let pose = pose.sanitized();
    // 先在猫自己的 192×192 里镜像，再整体平移到落点。
    let base = if pose.flip {
        Transform::from_scale(-1.0, 1.0)
            .post_translate(CANVAS as f32, 0.0)
            .post_translate(origin.0, origin.1)
    } else {
        Transform::from_translate(origin.0, origin.1)
    };
    let breathe = pose.body_dy;
    let body_t = base
        .post_translate(pose.body_dx, breathe)
        .post_concat(canvas::squash_about(BODY_PIVOT, pose.body_squash));

    let (hx, hy) = HEAD_AT[mode_index(pose.mode)];
    // 视线让头有微小的跟随。镜像时左右要反过来，否则看向鼠标的反方向。
    let (gx, gy) = if pose.flip {
        (-pose.gaze_x, pose.gaze_y)
    } else {
        (pose.gaze_x, pose.gaze_y)
    };
    let head_t = base
        .post_translate(pose.body_dx, breathe * 0.6)
        .post_translate(
            pose.head_dx + (hx - HEAD_CENTER.0) + gx * 1.5,
            pose.head_dy + (hy - HEAD_CENTER.1) + gy * 1.2,
        )
        .post_concat(canvas::rotate_about(
            (NECK.0 + hx - HEAD_CENTER.0, NECK.1 + hy - HEAD_CENTER.1),
            pose.head_tilt + gx * 5.0,
        ));

    if pose.prop == Prop::Nest {
        draw_nest(cv, look, body_t)?;
    }
    match pose.mode {
        BodyMode::Stand => draw_stand(cv, &pose, look, body_t)?,
        BodyMode::Sit => draw_sit(cv, &pose, look, body_t)?,
        BodyMode::Lie => draw_lie(cv, &pose, look, body_t)?,
    }
    draw_head(cv, &pose, look, head_t, (gx, gy))
}

/// 把猫画到画布左上角。
pub fn draw(cv: &mut Canvas, pose: &Pose, look: &Look) -> Option<()> {
    draw_at(cv, pose, look, (0.0, 0.0))
}

/// 猫窝：一只扁垫子，猫趴在上面睡。颜色固定，不跟毛色走。
fn draw_nest(cv: &mut Canvas, look: &Look, body_t: Transform) -> Option<()> {
    let rim = canvas::oval(30.0, 120.0, 176.0, 158.0)?;
    let inner = canvas::oval(40.0, 126.0, 166.0, 152.0)?;
    cv.outlined(&rim, rgb(0xD9_8A_86), look.outline, LINE, body_t);
    cv.fill(&inner, rgb(0xF2_B8_B2), body_t);
    Some(())
}

/// 小键盘：一块圆角板加两排键。画在身体之后、前爪之前，爪子才像搭在键盘上。
fn draw_keyboard(cv: &mut Canvas, look: &Look, body_t: Transform) -> Option<()> {
    let board = canvas::rounded_rect(104.0, 138.0, 176.0, 154.0, 4.0)?;
    cv.outlined(&board, rgb(0x6B_7B_8C), look.outline, 2.2, body_t);
    for row in 0..2 {
        for col in 0..6 {
            let (x, y) = (108.0 + col as f32 * 11.2, 141.5 + row as f32 * 6.0);
            if let Some(key) = canvas::rounded_rect(x, y, x + 8.6, y + 4.4, 1.2) {
                cv.fill(&key, rgb(0xEC_F0_F4), body_t);
            }
        }
    }
    Some(())
}

/// 坐姿的一只前爪：从胸口落到地面，可以抬起来敲键盘。
fn front_paw(cv: &mut Canvas, x: f32, lift: f32, look: &Look, body_t: Transform) -> Option<()> {
    let paw = canvas::rounded_rect(x, 100.0 - lift, x + 14.0, GROUND - lift, 7.0)?;
    cv.outlined(&paw, look.fur, look.outline, LINE, body_t);
    Some(())
}

fn mode_index(mode: BodyMode) -> usize {
    match mode {
        BodyMode::Stand => 0,
        BodyMode::Sit => 1,
        BodyMode::Lie => 2,
    }
}

fn draw_stand(cv: &mut Canvas, pose: &Pose, look: &Look, body_t: Transform) -> Option<()> {
    draw_tail(cv, pose, look, body_t, (54.0, 112.0), |wag| {
        // 站着时尾巴向左上翘。
        (30.0, 112.0, 14.0, 92.0 - wag * 4.0, 26.0, 66.0 - wag * 7.0)
    })?;
    draw_far_legs(cv, pose, look, body_t)?;

    let legs = [
        canvas::rounded_rect(
            LEG_X[0] + pose.leg_dx[0],
            GROUND - 50.0 - pose.leg_lift[0],
            LEG_X[0] + LEG_W + pose.leg_dx[0],
            GROUND - pose.leg_lift[0],
            7.0,
        )?,
        canvas::rounded_rect(
            LEG_X[2] + pose.leg_dx[2],
            GROUND - 50.0 - pose.leg_lift[2],
            LEG_X[2] + LEG_W + pose.leg_dx[2],
            GROUND - pose.leg_lift[2],
            7.0,
        )?,
    ];
    let body = canvas::oval(46.0, 78.0, 130.0, 134.0)?;
    cv.outlined_union(
        &[&body, &legs[0], &legs[1]],
        look.fur,
        look.outline,
        LINE,
        body_t,
    );
    let belly = canvas::oval(88.0, 104.0, 134.0, 136.0);
    cv.clipped(&body, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        for x in [62.0, 80.0, 98.0] {
            let mut sb = PathBuilder::new();
            sb.move_to(x, 70.0);
            sb.quad_to(x + 3.0, 86.0, x - 2.0, 98.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 7.0, Transform::identity());
            }
        }
    });
    Some(())
}

fn draw_sit(cv: &mut Canvas, pose: &Pose, look: &Look, body_t: Transform) -> Option<()> {
    // 坐着时尾巴绕到身前，贴着地面向右甩。
    draw_tail(cv, pose, look, body_t, (80.0, 136.0), |wag| {
        (
            44.0,
            144.0 + wag,
            150.0 + wag * 3.0,
            146.0,
            168.0 + wag * 4.0,
            138.0,
        )
    })?;
    // 后腿摊在地上成一圈底座。
    let base = canvas::oval(72.0, 122.0, 156.0, 152.0)?;
    let torso = canvas::oval(82.0, 76.0, 150.0, 146.0)?;
    let typing = pose.prop == Prop::Keyboard;
    let paws_moving = pose.paw_lift[0] > 0.5 || pose.paw_lift[1] > 0.5;
    if typing || paws_moving {
        // 爪子要单画：要么搭在键盘上，要么正抬着。
        cv.outlined_union(&[&base, &torso], look.fur, look.outline, LINE, body_t);
    } else {
        // 两条前腿从胸口直落地面，与身体连成一体。
        let legs = [
            canvas::rounded_rect(112.0, 100.0, 126.0, GROUND, 7.0)?,
            canvas::rounded_rect(130.0, 100.0, 144.0, GROUND, 7.0)?,
        ];
        cv.outlined_union(
            &[&base, &torso, &legs[0], &legs[1]],
            look.fur,
            look.outline,
            LINE,
            body_t,
        );
    }
    // 胸口的浅色毛。
    let chest = canvas::oval(100.0, 92.0, 146.0, 146.0);
    cv.clipped(&torso, body_t, |layer| {
        if let Some(chest) = &chest {
            layer.fill(chest, look.cream, Transform::identity());
        }
        // 背上的纹，在身体左上角。
        for (x, y) in [(92.0, 84.0), (104.0, 78.0)] {
            let mut sb = PathBuilder::new();
            sb.move_to(x, y);
            sb.quad_to(x - 4.0, y + 12.0, x - 1.0, y + 22.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 6.0, Transform::identity());
            }
        }
    });
    if typing {
        draw_keyboard(cv, look, body_t)?;
    }
    if typing || paws_moving {
        front_paw(cv, 112.0, pose.paw_lift[0], look, body_t)?;
        front_paw(cv, 130.0, pose.paw_lift[1], look, body_t)?;
    } else {
        // 两条前腿之间的分隔线，让腿看得出是两条。
        let mut pb = PathBuilder::new();
        pb.move_to(128.0, 128.0);
        pb.line_to(128.0, 146.0);
        if let Some(crease) = pb.finish() {
            cv.stroke(&crease, look.outline, 2.0, body_t);
        }
    }
    Some(())
}

fn draw_lie(cv: &mut Canvas, pose: &Pose, look: &Look, body_t: Transform) -> Option<()> {
    // 趴着时尾巴从身后绕到身前贴地。
    draw_tail(cv, pose, look, body_t, (52.0, 130.0), |wag| {
        (
            22.0,
            138.0,
            70.0,
            143.0 + wag * 1.0,
            130.0,
            145.0 + wag * 2.0,
        )
    })?;
    // 腿都收在身体底下，只剩一只前爪露在前面。
    let paw = canvas::rounded_rect(118.0, 134.0, 138.0, 150.0, 7.0)?;
    let body = canvas::oval(44.0, 102.0, 156.0, 152.0)?;
    cv.outlined_union(&[&body, &paw], look.fur, look.outline, LINE, body_t);
    let belly = canvas::oval(70.0, 128.0, 150.0, 154.0);
    cv.clipped(&body, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        for x in [66.0, 84.0, 102.0] {
            let mut sb = PathBuilder::new();
            sb.move_to(x, 98.0);
            sb.quad_to(x + 3.0, 112.0, x - 2.0, 124.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 7.0, Transform::identity());
            }
        }
    });
    Some(())
}

/// 尾巴是带描边的管子：先描粗的轮廓线，再描细的毛色线。`curve` 给出立方的两个控制点与终点。
fn draw_tail(
    cv: &mut Canvas,
    pose: &Pose,
    look: &Look,
    body_t: Transform,
    root: (f32, f32),
    curve: impl Fn(f32) -> (f32, f32, f32, f32, f32, f32),
) -> Option<()> {
    let wag = pose.tail_wag.to_radians().sin();
    let (c1x, c1y, c2x, c2y, tx, ty) = curve(wag);
    let tail_t = body_t.post_concat(canvas::rotate_about(root, pose.tail_lift));
    let mut tb = PathBuilder::new();
    tb.move_to(root.0, root.1);
    tb.cubic_to(c1x, c1y, c2x, c2y, tx, ty);
    let tail = tb.finish()?;
    cv.stroke(&tail, look.outline, 17.0, tail_t);
    cv.stroke(&tail, look.fur, 11.0, tail_t);
    // 尾尖一截深色。
    let mut tip = PathBuilder::new();
    let (mx, my) = ((c2x + tx) / 2.0, (c2y + ty) / 2.0);
    tip.move_to(mx, my);
    tip.line_to(tx, ty);
    if let Some(tip) = tip.finish() {
        cv.stroke(&tip, look.stripe, 11.0, tail_t);
    }
    Some(())
}

fn draw_far_legs(cv: &mut Canvas, pose: &Pose, look: &Look, body_t: Transform) -> Option<()> {
    for i in [1, 3] {
        let x = LEG_X[i] + pose.leg_dx[i];
        let lift = pose.leg_lift[i];
        let leg = canvas::rounded_rect(x, GROUND - 50.0 - lift, x + LEG_W, GROUND - lift, 7.0)?;
        cv.outlined(&leg, look.far, look.outline, LINE, body_t);
    }
    Some(())
}

/// `gaze` 是换算到画法坐标系里的视线，镜像时横坐标已经取反。
fn draw_head(
    cv: &mut Canvas,
    pose: &Pose,
    look: &Look,
    head_t: Transform,
    gaze: (f32, f32),
) -> Option<()> {
    // 耳朵在头后面画，头盖住耳根。
    let ears = [
        ((96.0, 56.0), (122.0, 37.0), (96.0, 18.0), pose.ear_l),
        ((132.0, 34.0), (160.0, 50.0), (154.0, 12.0), pose.ear_r),
    ];
    for (a, b, tip, tilt) in ears {
        let pivot = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let ear_t = head_t.post_concat(canvas::rotate_about(pivot, tilt));
        let outer = canvas::rounded_tri(a, b, tip, 5.0)?;
        cv.outlined(&outer, look.fur, look.outline, LINE, ear_t);
    }
    let inners = [
        ((102.0, 51.0), (118.0, 40.0), (102.0, 26.0), pose.ear_l),
        ((137.0, 38.0), (153.0, 48.0), (150.0, 20.0), pose.ear_r),
    ];
    for (a, b, tip, tilt) in inners {
        let pivot = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let ear_t = head_t.post_concat(canvas::rotate_about(pivot, tilt));
        let inner = canvas::rounded_tri(a, b, tip, 3.0)?;
        cv.fill(&inner, look.pink, ear_t);
    }

    let head = canvas::oval(90.0, 34.0, 168.0, 104.0)?;
    cv.outlined(&head, look.fur, look.outline, LINE, head_t);
    // 头顶三道短纹，裁在头里免得戳出轮廓。
    let mut hb = PathBuilder::new();
    for x in [118.0, 130.0, 142.0] {
        hb.move_to(x - 1.0, 34.0);
        hb.quad_to(x + 0.5, 41.0, x - 0.5, 47.0);
    }
    let marks = hb.finish();
    cv.clipped(&head, head_t, |layer| {
        if let Some(marks) = &marks {
            layer.stroke(marks, look.stripe, 4.5, Transform::identity());
        }
    });

    draw_face(cv, pose, look, head_t, gaze)?;
    if pose.mode == BodyMode::Lie && pose.eye_open < 0.2 {
        draw_zzz(cv, head_t)?;
    }
    Some(())
}

/// 趴着睡着时头上飘三串 z。
fn draw_zzz(cv: &mut Canvas, head_t: Transform) -> Option<()> {
    use std::f32::consts::TAU;
    let t = head_t;
    for (i, (x, y, size)) in [(176.0, 30.0, 6.0), (186.0, 16.0, 4.5), (192.0, 5.0, 3.2)]
        .iter()
        .enumerate()
    {
        let phase = (i as f32) * 2.1;
        let bob = (phase.sin()) * 1.5;
        let mut pb = PathBuilder::new();
        pb.move_to(x - size, y + bob - size * 0.5);
        pb.line_to(x + size, y + bob - size * 0.5);
        pb.line_to(x - size, y + bob + size * 0.5);
        pb.line_to(x + size, y + bob + size * 0.5);
        if let Some(z) = pb.finish() {
            cv.stroke(&z, rgba(0x4A_33_24, 150), 1.8, t);
        }
    }
    let _ = TAU;
    Some(())
}

fn draw_face(
    cv: &mut Canvas,
    pose: &Pose,
    look: &Look,
    head_t: Transform,
    gaze: (f32, f32),
) -> Option<()> {
    let sides = [(118.0, pose.eye_l), (150.0, pose.eye_r)];
    for (ex, side) in sides {
        let ey = 66.0;
        let open = (pose.eye_open * side).clamp(0.0, 1.0);
        if open < 0.12 {
            let mut pb = PathBuilder::new();
            pb.move_to(ex - 9.0, ey - 1.0);
            pb.quad_to(ex, ey + 7.0, ex + 9.0, ey - 1.0);
            let closed = pb.finish()?;
            cv.stroke(&closed, look.outline, 2.4, head_t);
            continue;
        }
        let ry = 12.0 * open;
        let white = canvas::oval(ex - 9.5, ey - ry, ex + 9.5, ey + ry)?;
        cv.outlined(
            &white,
            Color::from_rgba8(255, 255, 255, 255),
            look.outline,
            2.2,
            head_t,
        );
        // 瞳孔随视线移动，裁在眼白里。偏移在镜像后的坐标系里生效，所以要用换算过的视线。
        let (px, py) = (ex + gaze.0 * 3.0, ey + gaze.1 * 2.5);
        let pupil = canvas::oval(px - 7.0, py - 10.5 * open, px + 7.0, py + 10.5 * open)?;
        let gloss_big = canvas::oval(px - 5.0, py - 9.5 * open, px - 0.5, py - 4.5 * open)?;
        let gloss_small = canvas::oval(px + 2.0, py + 3.0, px + 4.5, py + 5.5)?;
        cv.clipped(&white, head_t, |layer| {
            layer.fill(&pupil, look.eye, Transform::identity());
            layer.fill(
                &gloss_big,
                Color::from_rgba8(255, 255, 255, 235),
                Transform::identity(),
            );
            layer.fill(
                &gloss_small,
                Color::from_rgba8(255, 255, 255, 160),
                Transform::identity(),
            );
        });
    }

    let nose = canvas::rounded_tri((129.5, 78.0), (138.5, 78.0), (134.0, 83.5), 2.0)?;
    cv.outlined(&nose, rgb(0xEE_8A_7A), look.outline, 1.8, head_t);
    let mut mb = PathBuilder::new();
    mb.move_to(134.0, 84.0);
    mb.quad_to(129.0, 91.0, 123.0, 86.0);
    mb.move_to(134.0, 84.0);
    mb.quad_to(139.0, 91.0, 145.0, 86.0);
    let mouth = mb.finish()?;
    cv.stroke(&mouth, look.outline, 1.8, head_t);

    let blush = rgba(0xF7_A0_9A, (110.0 * pose.blush).max(0.0) as u8);
    for (l, r) in [(102.0, 114.0), (154.0, 166.0)] {
        if let Some(cheek) = canvas::oval(l, 76.0, r, 85.0) {
            cv.fill(&cheek, blush, head_t);
        }
    }

    let mut wb = PathBuilder::new();
    for (x0, y0, x1, y1) in [
        (108.0, 82.0, 92.0, 79.0),
        (108.0, 86.0, 93.0, 89.0),
        (160.0, 82.0, 176.0, 79.0),
        (160.0, 86.0, 175.0, 89.0),
    ] {
        wb.move_to(x0, y0);
        wb.quad_to((x0 + x1) / 2.0, y0 - 2.0, x1, y1);
    }
    let whiskers = wb.finish()?;
    cv.stroke(&whiskers, rgba(0x4A_33_24, 170), 1.3, head_t);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_pose_has_pixels_in_expected_places() {
        let f = render(&Pose::default(), &Look::orange(), 1.0).unwrap();
        assert_eq!((f.width, f.height), (CANVAS, CANVAS));
        for (x, y) in [(134, 66), (80, 110), (65, 148)] {
            assert!(f.is_opaque_at(x, y), "{x},{y} should be opaque");
        }
        for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
            assert!(!f.is_opaque_at(x, y), "{x},{y} should be clear");
        }
    }

    #[test]
    fn flip_mirrors_horizontally() {
        let normal = render(&Pose::default(), &Look::orange(), 1.0).unwrap();
        let flipped = render(
            &Pose {
                flip: true,
                ..Pose::default()
            },
            &Look::orange(),
            1.0,
        )
        .unwrap();
        let (l, t, r, b) = normal.opaque_bounds().unwrap();
        let (fl, ft, fr, fb) = flipped.opaque_bounds().unwrap();
        assert_eq!((b, r - l), (fb, fr - fl));
        assert_eq!(l, CANVAS as i32 - 1 - fr);
        assert_eq!(t, ft);
    }

    #[test]
    fn closed_eyes_and_gaze_still_render() {
        let p = Pose {
            eye_open: 0.0,
            gaze_x: 1.0,
            gaze_y: -1.0,
            flip: true,
            ..Pose::default()
        };
        let f = render(&p, &Look::orange(), 2.0).unwrap();
        assert_eq!((f.width, f.height), (CANVAS * 2, CANVAS * 2));
        // 朝左时镜子在 192-134-1=57 那一侧，眼白位置换成闭眼的弧线，头仍然在那里。
        assert!(f.is_opaque_at(57 * 2 + 1, 60 * 2));
    }

    #[test]
    fn sit_and_lie_keep_feet_on_ground() {
        for mode in [BodyMode::Sit, BodyMode::Lie] {
            let f = render(
                &Pose {
                    mode,
                    ..Pose::default()
                },
                &Look::orange(),
                1.0,
            )
            .unwrap();
            let (_, _, _, bottom) = f.opaque_bounds().unwrap();
            // 描边压在 150 的脚底线上，各向外伸一半线宽。
            assert!((150..=155).contains(&bottom), "{mode:?} bottom {bottom}");
            // 头部中心附近有毛。
            let (hx, hy) = HEAD_AT[mode_index(mode)];
            assert!(f.is_opaque_at(hx as i32, hy as i32));
        }
    }

    /// 某种颜色的像素在整帧里的重心横坐标，找不到返回 None。
    fn centroid_x(f: &Frame, rgba: [u8; 4]) -> Option<f32> {
        let pixels = f.width as u64 * f.height as u64;
        let mut sum = 0u64;
        let mut n = 0u64;
        for i in 0..pixels {
            if f.rgba[i as usize * 4..i as usize * 4 + 4] == rgba {
                sum += i % f.width as u64;
                n += 1;
            }
        }
        (n > 0).then(|| sum as f32 / n as f32)
    }

    #[test]
    fn pupils_look_toward_the_cursor_even_when_flipped() {
        for flip in [false, true] {
            // 瞳孔重心相对眼白重心偏右，才算看向屏幕右方。
            let offset = |gaze: f32| {
                let f = render(
                    &Pose {
                        gaze_x: gaze,
                        flip,
                        ..Pose::default()
                    },
                    &Look::orange(),
                    1.0,
                )
                .unwrap();
                let pupil = centroid_x(&f, [0x3B, 0x2A, 0x1E, 255]).unwrap();
                let white = centroid_x(&f, [255, 255, 255, 255]).unwrap();
                pupil - white
            };
            let (right, left) = (offset(1.0), offset(-1.0));
            assert!(right > left + 4.0, "flip={flip}: 看右 {right}，看左 {left}");
        }
    }

    #[test]
    fn bad_scale_falls_back_to_one() {
        assert!(render(&Pose::default(), &Look::orange(), 0.0).is_some());
    }
}

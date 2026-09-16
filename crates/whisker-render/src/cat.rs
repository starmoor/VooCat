//! 默认猫的程序化画法。坐标是 192×192 的逻辑画布，猫朝右站着，朝左时整体镜像。
//! 形状全靠常量与 Pose 参数，mod 换形象时改 Look 的配色，或另写一个 draw。

use tiny_skia::{Color, PathBuilder, Transform};

use crate::canvas::{self, Canvas};
use crate::frame::Frame;
use whisker_core::pose::Pose;

/// 逻辑画布边长。
pub const CANVAS: u32 = 192;

/// 脖子支点，头的偏移与倾斜绕它转。
const NECK: (f32, f32) = (118.0, 92.0);
/// 身体的中心与脚底线，压扁拉长绕它们算。
const BODY_PIVOT: (f32, f32) = (88.0, 150.0);
const GROUND: f32 = 150.0;
/// 描边线宽，逻辑像素。
const LINE: f32 = 3.0;
/// 头部中心在逻辑画布里的位置，视线与朝向以它为基准。
pub const HEAD_CENTER: (f32, f32) = (129.0, 69.0);
/// 四条腿的根部横坐标，顺序与 `Pose::leg_dx` 一致：前左、前右、后左、后右。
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

/// 把猫画到现成的画布左上角。几何常量若拼不出合法路径就返回 None，这一帧留空。
pub fn draw(cv: &mut Canvas, pose: &Pose, look: &Look) -> Option<()> {
    let pose = pose.sanitized();
    let base = if pose.flip {
        Transform::from_scale(-1.0, 1.0).post_translate(CANVAS as f32, 0.0)
    } else {
        Transform::identity()
    };
    let body_t = base
        .post_translate(pose.body_dx, pose.body_dy)
        .post_concat(canvas::squash_about(BODY_PIVOT, pose.body_squash));

    // 视线让头有微小的跟随。镜像时左右要反过来，否则看向鼠标的反方向。
    let (gx, gy) = if pose.flip {
        (-pose.gaze_x, pose.gaze_y)
    } else {
        (pose.gaze_x, pose.gaze_y)
    };
    let head_t = base
        .post_translate(pose.body_dx, pose.body_dy)
        .post_translate(pose.head_dx + gx * 1.5, pose.head_dy + gy * 1.2)
        .post_concat(canvas::rotate_about(NECK, pose.head_tilt + gx * 5.0));

    draw_tail(cv, &pose, look, body_t)?;
    draw_far_legs(cv, &pose, look)?;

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

    draw_head(cv, &pose, look, head_t, (gx, gy))
}

fn draw_tail(cv: &mut Canvas, pose: &Pose, look: &Look, body_t: Transform) -> Option<()> {
    // 尾巴是带描边的管子：先描粗的轮廓线，再描细的毛色线。
    let wag = pose.tail_wag.to_radians().sin();
    let tail_t = body_t.post_concat(canvas::rotate_about((54.0, 112.0), pose.tail_lift));
    let mut tb = PathBuilder::new();
    tb.move_to(54.0, 112.0);
    tb.cubic_to(30.0, 112.0, 14.0, 92.0 - wag * 4.0, 26.0, 66.0 - wag * 7.0);
    let tail = tb.finish()?;
    cv.stroke(&tail, look.outline, 17.0, tail_t);
    cv.stroke(&tail, look.fur, 11.0, tail_t);
    Some(())
}

fn draw_far_legs(cv: &mut Canvas, pose: &Pose, look: &Look) -> Option<()> {
    for i in [1, 3] {
        let x = LEG_X[i] + pose.leg_dx[i];
        let lift = pose.leg_lift[i];
        let leg = canvas::rounded_rect(x, GROUND - 50.0 - lift, x + LEG_W, GROUND - lift, 7.0)?;
        cv.outlined(&leg, look.far, look.outline, LINE, Transform::identity());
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
            // 闭眼是一道向下弯的弧，笑着睡。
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
    // 嘴是 ω 形。
    let mut mb = PathBuilder::new();
    mb.move_to(134.0, 84.0);
    mb.quad_to(129.0, 91.0, 123.0, 86.0);
    mb.move_to(134.0, 84.0);
    mb.quad_to(139.0, 91.0, 145.0, 86.0);
    let mouth = mb.finish()?;
    cv.stroke(&mouth, look.outline, 1.8, head_t);

    let blush = rgba(0xF7_A0_9A, (110.0 * pose.blush) as u8);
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
        // 头、身体、脚尖都有像素，四角没有。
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
        // 朝左时镜子在 192-134-1=57 那一侧，眼白仍是实心的。
        assert!(f.is_opaque_at(57 * 2 + 1, 66 * 2));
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

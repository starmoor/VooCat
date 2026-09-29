//! 默认猫的程序化画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。
//! 三种大形态：站、坐、趴。形状全靠常量与 Pose 参数，mod 换形象时改 Look 的配色，或另写一个 draw。

use tiny_skia::{Color, PathBuilder, Transform};
use whisker_core::pose::{BodyMode, HEAD_CENTER, Pose, Prop};

use crate::canvas::{self, Canvas};
use crate::frame::Frame;

/// 逻辑画布边长。
pub const CANVAS: u32 = 192;

/// 脖子支点，头的偏移与倾斜绕它转。
const NECK: (f32, f32) = (118.0, 92.0);
/// 站姿身体的中心与脚底线，压扁拉长绕它们算。
const BODY_PIVOT: (f32, f32) = (88.0, 150.0);
const GROUND: f32 = 150.0;
/// 描边线宽，逻辑像素。
pub(crate) const LINE: f32 = 3.0;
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

pub(crate) fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

pub(crate) fn rgba(hex: u32, alpha: u8) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

/// 按姿态画一只猫，返回像素尺寸的帧。缩放不是正数时按 1 处理。
pub fn render(pose: &Pose, look: &Look, scale: f32) -> Option<Frame> {
    let mut cv = Canvas::new(CANVAS, CANVAS, scale)?;
    draw(&mut cv, pose, look)?;
    Some(cv.into_frame())
}

/// 身体或头的两套变换。绕支点的旋转必须接在猫自己坐标系里的 `local` 后面，
/// 所以它留着；画形状用的是已经平移到落点的 `at()`。
#[derive(Clone, Copy)]
struct Part {
    local: Transform,
    origin: (f32, f32),
}

impl Part {
    /// 已经平移到落点，直接拿去画形状。
    fn at(&self) -> Transform {
        self.local.post_translate(self.origin.0, self.origin.1)
    }

    /// 再绕 `pivot` 转一下才落到画布上。尾巴、耳朵用。
    fn rotated(&self, pivot: (f32, f32), degrees: f32) -> Transform {
        self.local
            .post_concat(canvas::rotate_about(pivot, degrees))
            .post_translate(self.origin.0, self.origin.1)
    }
}

/// 不是有限数的参数换回默认值。`sanitized` 里的 clamp 管不了 NaN，而路径只要沾上一个
/// 就拼不出来，整只猫那一帧是空的，主循环还会把它当成渲染失败一路报到退出。
fn finite_pose(mut pose: Pose) -> Pose {
    let d = Pose::default();
    let scalars = [
        (&mut pose.body_dx, d.body_dx),
        (&mut pose.body_dy, d.body_dy),
        (&mut pose.body_squash, d.body_squash),
        (&mut pose.head_dx, d.head_dx),
        (&mut pose.head_dy, d.head_dy),
        (&mut pose.head_tilt, d.head_tilt),
        (&mut pose.ear_l, d.ear_l),
        (&mut pose.ear_r, d.ear_r),
        (&mut pose.eye_open, d.eye_open),
        (&mut pose.eye_l, d.eye_l),
        (&mut pose.eye_r, d.eye_r),
        (&mut pose.gaze_x, d.gaze_x),
        (&mut pose.gaze_y, d.gaze_y),
        (&mut pose.blush, d.blush),
        (&mut pose.tail_lift, d.tail_lift),
        (&mut pose.tail_wag, d.tail_wag),
        (&mut pose.cover_eyes, d.cover_eyes),
        (&mut pose.cover_peek, d.cover_peek),
    ];
    for (value, default) in scalars {
        if !value.is_finite() {
            *value = default;
        }
    }
    for (value, default) in pose
        .leg_dx
        .iter_mut()
        .zip(d.leg_dx)
        .chain(pose.leg_lift.iter_mut().zip(d.leg_lift))
        .chain(pose.paw_lift.iter_mut().zip(d.paw_lift))
    {
        if !value.is_finite() {
            *value = default;
        }
    }
    pose
}

/// 把猫画到画布的 `(origin_x, origin_y)` 处，占 192×192 的逻辑区域。
/// 几何常量若拼不出合法路径就返回 None，这一帧留空。
pub fn draw_at(cv: &mut Canvas, pose: &Pose, look: &Look, origin: (f32, f32)) -> Option<()> {
    let pose = finite_pose(pose.sanitized());
    // 压扁、歪头、甩尾都绕猫自己坐标系里的支点转，所以镜像之后的变换先在 192×192 里算完，
    // 最后才平移到落点。支点要是落在平移之后，猫画到窗口下半截时就会绕着头顶上方的点转。
    let base = if pose.flip {
        Transform::from_scale(-1.0, 1.0).post_translate(CANVAS as f32, 0.0)
    } else {
        Transform::identity()
    };
    let breathe = pose.body_dy;
    let body = Part {
        local: base
            .post_translate(pose.body_dx, breathe)
            .post_concat(canvas::squash_about(BODY_PIVOT, pose.body_squash)),
        origin,
    };

    // 脸的部件都相对站姿的头部中心定义，其他形态整体平移过去。头在哪以内核的表为准，视线才对得上。
    let (hx, hy) = pose.mode.head_center();
    // 视线让头有微小的跟随。镜像时左右要反过来，否则看向鼠标的反方向。
    let (gx, gy) = if pose.flip {
        (-pose.gaze_x, pose.gaze_y)
    } else {
        (pose.gaze_x, pose.gaze_y)
    };
    let head = Part {
        local: base
            .post_translate(pose.body_dx, breathe * 0.6)
            .post_translate(
                pose.head_dx + (hx - HEAD_CENTER.0) + gx * 1.5,
                pose.head_dy + (hy - HEAD_CENTER.1) + gy * 1.2,
            )
            .post_concat(canvas::rotate_about(
                (NECK.0 + hx - HEAD_CENTER.0, NECK.1 + hy - HEAD_CENTER.1),
                pose.head_tilt + gx * 5.0,
            )),
        origin,
    };

    if pose.prop == Prop::Nest {
        draw_nest(cv, look, body.at())?;
    }
    match pose.mode {
        BodyMode::Stand => draw_stand(cv, &pose, look, body)?,
        BodyMode::Sit => draw_sit(cv, &pose, look, body)?,
        BodyMode::Lie => draw_lie(cv, &pose, look, body)?,
    }
    draw_head(cv, &pose, look, head, (gx, gy))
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

fn draw_stand(cv: &mut Canvas, pose: &Pose, look: &Look, body: Part) -> Option<()> {
    draw_tail(cv, pose, look, body, (54.0, 112.0), |wag| {
        // 站着时尾巴向左上翘。
        (30.0, 112.0, 14.0, 92.0 - wag * 4.0, 26.0, 66.0 - wag * 7.0)
    })?;
    draw_far_legs(cv, pose, look, body.at())?;
    let body_t = body.at();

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

fn draw_sit(cv: &mut Canvas, pose: &Pose, look: &Look, body: Part) -> Option<()> {
    // 坐着时尾巴绕到身前，贴着地面向右甩。
    draw_tail(cv, pose, look, body, (80.0, 136.0), |wag| {
        (
            44.0,
            144.0 + wag,
            150.0 + wag * 3.0,
            146.0,
            168.0 + wag * 4.0,
            138.0,
        )
    })?;
    let body_t = body.at();
    // 后腿摊在地上成一圈底座。
    let base = canvas::oval(72.0, 122.0, 156.0, 152.0)?;
    let torso = canvas::oval(82.0, 76.0, 150.0, 146.0)?;
    let typing = pose.prop == Prop::Keyboard;
    let covering = pose.cover_eyes > 0.05;
    let paws_moving = pose.paw_lift[0] > 0.5 || pose.paw_lift[1] > 0.5;
    if typing || paws_moving || covering {
        // 爪子要单画：搭在键盘上、抬着，或者举到脸上捂眼。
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
    if covering {
        // 捂眼时前爪画在头前面，这里不画落地的腿。
    } else if typing || paws_moving {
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

fn draw_lie(cv: &mut Canvas, pose: &Pose, look: &Look, body: Part) -> Option<()> {
    // 趴着时尾巴从身后绕到身前贴地。
    draw_tail(cv, pose, look, body, (52.0, 130.0), |wag| {
        (
            22.0,
            138.0,
            70.0,
            143.0 + wag * 1.0,
            130.0,
            145.0 + wag * 2.0,
        )
    })?;
    let body_t = body.at();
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
    body: Part,
    root: (f32, f32),
    curve: impl Fn(f32) -> (f32, f32, f32, f32, f32, f32),
) -> Option<()> {
    let wag = pose.tail_wag.to_radians().sin();
    let (c1x, c1y, c2x, c2y, tx, ty) = curve(wag);
    let tail_t = body.rotated(root, pose.tail_lift);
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
    head: Part,
    gaze: (f32, f32),
) -> Option<()> {
    let head_t = head.at();
    // 耳朵在头后面画，头盖住耳根。
    let ears = [
        ((96.0, 56.0), (122.0, 37.0), (96.0, 18.0), pose.ear_l),
        ((132.0, 34.0), (160.0, 50.0), (154.0, 12.0), pose.ear_r),
    ];
    for (a, b, tip, tilt) in ears {
        let pivot = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let ear_t = head.rotated(pivot, tilt);
        let outer = canvas::rounded_tri(a, b, tip, 5.0)?;
        cv.outlined(&outer, look.fur, look.outline, LINE, ear_t);
    }
    let inners = [
        ((102.0, 51.0), (118.0, 40.0), (102.0, 26.0), pose.ear_l),
        ((137.0, 38.0), (153.0, 48.0), (150.0, 20.0), pose.ear_r),
    ];
    for (a, b, tip, tilt) in inners {
        let pivot = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let ear_t = head.rotated(pivot, tilt);
        let inner = canvas::rounded_tri(a, b, tip, 3.0)?;
        cv.fill(&inner, look.pink, ear_t);
    }

    let head_oval = canvas::oval(90.0, 34.0, 168.0, 104.0)?;
    cv.outlined(&head_oval, look.fur, look.outline, LINE, head_t);
    // 头顶三道短纹，裁在头里免得戳出轮廓。
    let mut hb = PathBuilder::new();
    for x in [118.0, 130.0, 142.0] {
        hb.move_to(x - 1.0, 34.0);
        hb.quad_to(x + 0.5, 41.0, x - 0.5, 47.0);
    }
    let marks = hb.finish();
    cv.clipped(&head_oval, head_t, |layer| {
        if let Some(marks) = &marks {
            layer.stroke(marks, look.stripe, 4.5, Transform::identity());
        }
    });

    draw_face(cv, pose, look, head_t, gaze)?;
    if pose.cover_eyes > 0.05 {
        draw_cover_paws(cv, pose, look, head)?;
    }
    if pose.mode == BodyMode::Lie && pose.eye_open < 0.2 {
        draw_zzz(cv, head_t)?;
    }
    Some(())
}

/// 输密码时举到眼前的双前爪；`cover_peek` 大于 0 时微微挪开一点，让眼睛从爪缝里偷瞄出来。
fn draw_cover_paws(cv: &mut Canvas, pose: &Pose, look: &Look, head: Part) -> Option<()> {
    let base_y = 112.0 - 46.0 * pose.cover_eyes;
    let peek_dx = 5.0 * pose.cover_peek;
    let peek_dy = 9.0 * pose.cover_peek;
    let paws = [
        (117.0 - peek_dx, base_y + peek_dy, -12.0),
        (151.0 + peek_dx, base_y + peek_dy, 12.0),
    ];
    for (cx, cy, tilt) in paws {
        let paw_t = head.rotated((cx, cy), tilt);
        let paw = canvas::rounded_rect(cx - 12.0, cy - 11.0, cx + 12.0, cy + 16.0, 10.0)?;
        cv.outlined(&paw, look.fur, look.outline, LINE, paw_t);
        // 爪尖浅色与两道趾缝，让抬起的前爪一眼看得出是猫爪。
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
mod tests;

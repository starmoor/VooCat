//! 默认猫的程序化画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。
//! 三种大形态：站、坐、趴。采用有机三次贝塞尔曲线建模与三层猫眼（眼白 + 虹膜 + 纯黑瞳孔），
//! 形状全靠常量与 Pose 参数，mod 换形象时改 Look 的配色，或另写一个 draw。

use tiny_skia::{Color, Path, PathBuilder, Transform};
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
pub(crate) const LINE: f32 = 2.8;
/// 站姿四条腿的根部横坐标，顺序与 `Pose::leg_dx` 一致：前左、前右、后左、后右。
const LEG_X: [f32; 4] = [104.0, 98.0, 58.0, 72.0];
const LEG_W: f32 = 15.0;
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

    let (hx, hy) = pose.mode.head_center();
    let (gx, gy) = if pose.flip {
        (-pose.gaze_x, pose.gaze_y)
    } else {
        (pose.gaze_x, pose.gaze_y)
    };
    let head = Part {
        local: base
            .post_translate(pose.body_dx, breathe * 0.6)
            .post_translate(
                pose.head_dx + (hx - HEAD_CENTER.0) + gx * 1.6,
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

/// 有机站姿躯干：背部微拱、胸口饱满、腹部收弧。
fn stand_torso_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(50.0, 108.0);
    // 臀部弧线向上到拱背
    pb.cubic_to(46.0, 86.0, 66.0, 76.0, 92.0, 78.0);
    // 肩颈与饱满胸口
    pb.cubic_to(116.0, 80.0, 134.0, 92.0, 132.0, 112.0);
    // 腹部下沿柔和过渡回后腿根
    pb.cubic_to(130.0, 130.0, 108.0, 135.0, 86.0, 134.0);
    pb.cubic_to(64.0, 133.0, 52.0, 124.0, 50.0, 108.0);
    pb.close();
    pb.finish()
}

/// 有机坐姿躯干：梨形圆润底座，自然托起胸口与脖颈。
fn sit_torso_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(74.0, 134.0);
    // 后背顺滑向上收窄到肩部
    pb.cubic_to(72.0, 104.0, 86.0, 76.0, 116.0, 76.0);
    // 胸口前凸向下落到前腿根
    pb.cubic_to(142.0, 76.0, 152.0, 100.0, 154.0, 128.0);
    // 底座贴地线
    pb.cubic_to(156.0, 146.0, 142.0, 152.0, 114.0, 152.0);
    pb.cubic_to(86.0, 152.0, 74.0, 146.0, 74.0, 134.0);
    pb.close();
    pb.finish()
}

/// 有机趴姿躯干：圆润面包体，贴紧地面线。
fn lie_torso_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(44.0, 134.0);
    pb.cubic_to(42.0, 108.0, 68.0, 98.0, 102.0, 100.0);
    pb.cubic_to(134.0, 102.0, 156.0, 114.0, 156.0, 134.0);
    pb.cubic_to(156.0, 149.0, 140.0, 152.0, 100.0, 152.0);
    pb.cubic_to(60.0, 152.0, 44.0, 148.0, 44.0, 134.0);
    pb.close();
    pb.finish()
}

/// 有机猫头轮廓：额头柔和微平，两侧面颊丰满带一点软萌颊毛感，下巴圆润收口。
fn head_contour_path() -> Option<Path> {
    let mut pb = PathBuilder::new();
    // 额头顶中点出发，顺时针画一圈
    pb.move_to(129.0, 34.0);
    // 右额 -> 右耳根 -> 右面颊
    pb.cubic_to(151.0, 34.0, 167.0, 48.0, 168.5, 67.5);
    // 右面颊鼓起（颊毛感）-> 下巴
    pb.cubic_to(170.0, 86.0, 156.0, 103.5, 129.0, 104.0);
    // 下巴 -> 左面颊鼓起
    pb.cubic_to(102.0, 103.5, 88.0, 86.0, 89.5, 67.5);
    // 左面颊 -> 左额 -> 回顶中点
    pb.cubic_to(91.0, 48.0, 107.0, 34.0, 129.0, 34.0);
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

/// 在爪子底部画浅色白袜尖与两道细腻趾缝。
fn draw_paw_tip(cv: &mut Canvas, x: f32, y_bottom: f32, w: f32, look: &Look, t: Transform) {
    if let Some(mitten) = canvas::oval(x + 1.5, y_bottom - 9.5, x + w - 1.5, y_bottom - 1.0) {
        cv.fill(&mitten, look.cream, t);
    }
    let mut toes = PathBuilder::new();
    let cx = x + w * 0.5;
    for dx in [-2.6, 2.6] {
        toes.move_to(cx + dx, y_bottom - 5.0);
        toes.line_to(cx + dx, y_bottom - 1.2);
    }
    if let Some(toes) = toes.finish() {
        cv.stroke(&toes, look.outline, 1.3, t);
    }
}

/// 坐姿的一只前爪：从胸口落到地面，可以抬起来敲键盘。
fn front_paw(cv: &mut Canvas, x: f32, lift: f32, look: &Look, body_t: Transform) -> Option<()> {
    let paw = canvas::rounded_rect(x, 100.0 - lift, x + 14.5, GROUND - lift, 7.2)?;
    cv.outlined(&paw, look.fur, look.outline, LINE, body_t);
    draw_paw_tip(cv, x, GROUND - lift, 14.5, look, body_t);
    Some(())
}

fn draw_stand(cv: &mut Canvas, pose: &Pose, look: &Look, body: Part) -> Option<()> {
    draw_tail(cv, pose, look, body, (54.0, 110.0), |wag| {
        // 站着时毛茸茸的尾巴向左上优雅卷翘。
        (28.0, 112.0, 12.0, 88.0 - wag * 4.5, 28.0, 62.0 - wag * 7.5)
    })?;
    draw_far_legs(cv, pose, look, body.at())?;
    let body_t = body.at();

    let legs = [
        canvas::rounded_rect(
            LEG_X[0] + pose.leg_dx[0],
            GROUND - 48.0 - pose.leg_lift[0],
            LEG_X[0] + LEG_W + pose.leg_dx[0],
            GROUND - pose.leg_lift[0],
            7.2,
        )?,
        canvas::rounded_rect(
            LEG_X[2] + pose.leg_dx[2],
            GROUND - 48.0 - pose.leg_lift[2],
            LEG_X[2] + LEG_W + pose.leg_dx[2],
            GROUND - pose.leg_lift[2],
            7.2,
        )?,
    ];
    let torso = stand_torso_path()?;
    cv.outlined_union(
        &[&torso, &legs[0], &legs[1]],
        look.fur,
        look.outline,
        LINE,
        body_t,
    );
    // 近侧两条腿的白袜爪尖与趾缝
    draw_paw_tip(
        cv,
        LEG_X[0] + pose.leg_dx[0],
        GROUND - pose.leg_lift[0],
        LEG_W,
        look,
        body_t,
    );
    draw_paw_tip(
        cv,
        LEG_X[2] + pose.leg_dx[2],
        GROUND - pose.leg_lift[2],
        LEG_W,
        look,
        body_t,
    );

    let belly = canvas::oval(84.0, 102.0, 134.0, 137.0);
    cv.clipped(&torso, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        for x in [62.0, 78.0, 94.0] {
            let mut sb = PathBuilder::new();
            sb.move_to(x, 74.0);
            sb.quad_to(x + 3.5, 88.0, x - 2.0, 100.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 6.2, Transform::identity());
            }
        }
    });
    Some(())
}

fn draw_sit(cv: &mut Canvas, pose: &Pose, look: &Look, body: Part) -> Option<()> {
    // 坐着时尾巴绕到身前，贴着地面向右轻摆。
    draw_tail(cv, pose, look, body, (78.0, 136.0), |wag| {
        (
            42.0,
            144.0 + wag,
            148.0 + wag * 3.0,
            147.0,
            168.0 + wag * 4.0,
            138.0,
        )
    })?;
    let body_t = body.at();
    let torso = sit_torso_path()?;
    let typing = pose.prop == Prop::Keyboard;
    let covering = pose.cover_eyes > 0.05;
    let paws_moving = pose.paw_lift[0] > 0.5 || pose.paw_lift[1] > 0.5;
    if typing || paws_moving || covering {
        cv.outlined(&torso, look.fur, look.outline, LINE, body_t);
    } else {
        let legs = [
            canvas::rounded_rect(112.0, 102.0, 126.5, GROUND, 7.2)?,
            canvas::rounded_rect(130.0, 102.0, 144.5, GROUND, 7.2)?,
        ];
        cv.outlined_union(
            &[&torso, &legs[0], &legs[1]],
            look.fur,
            look.outline,
            LINE,
            body_t,
        );
    }
    // 胸口蓬松浅色围脖毛
    let chest = canvas::oval(98.0, 88.0, 146.0, 144.0);
    cv.clipped(&torso, body_t, |layer| {
        if let Some(chest) = &chest {
            layer.fill(chest, look.cream, Transform::identity());
        }
        for (x, y) in [(88.0, 86.0), (100.0, 78.0)] {
            let mut sb = PathBuilder::new();
            sb.move_to(x, y);
            sb.quad_to(x - 4.0, y + 12.0, x - 1.0, y + 23.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 5.8, Transform::identity());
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
        draw_paw_tip(cv, 112.0, GROUND, 14.5, look, body_t);
        draw_paw_tip(cv, 130.0, GROUND, 14.5, look, body_t);
        let mut pb = PathBuilder::new();
        pb.move_to(128.2, 126.0);
        pb.line_to(128.2, 147.0);
        if let Some(crease) = pb.finish() {
            cv.stroke(&crease, look.outline, 1.8, body_t);
        }
    }
    Some(())
}

fn draw_lie(cv: &mut Canvas, pose: &Pose, look: &Look, body: Part) -> Option<()> {
    // 趴着时尾巴从身后绕到身前贴地。
    draw_tail(cv, pose, look, body, (50.0, 130.0), |wag| {
        (
            20.0,
            138.0,
            70.0,
            143.0 + wag * 1.0,
            130.0,
            145.0 + wag * 2.0,
        )
    })?;
    let body_t = body.at();
    let paw_l = canvas::rounded_rect(114.0, 135.0, 133.0, GROUND, 7.0)?;
    let paw_r = canvas::rounded_rect(128.0, 135.0, 147.0, GROUND, 7.0)?;
    let torso = lie_torso_path()?;
    cv.outlined_union(
        &[&torso, &paw_l, &paw_r],
        look.fur,
        look.outline,
        LINE,
        body_t,
    );
    let belly = canvas::oval(68.0, 126.0, 150.0, 154.0);
    cv.clipped(&torso, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        for x in [64.0, 82.0, 100.0] {
            let mut sb = PathBuilder::new();
            sb.move_to(x, 98.0);
            sb.quad_to(x + 3.5, 112.0, x - 2.0, 124.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 6.2, Transform::identity());
            }
        }
    });
    draw_paw_tip(cv, 114.0, GROUND, 19.0, look, body_t);
    draw_paw_tip(cv, 128.0, GROUND, 19.0, look, body_t);
    Some(())
}

/// 蓬松尾巴：外轮廓描边 + 主毛色 + 尾尖环纹与深色尾梢。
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
    cv.stroke(&tail, look.outline, 17.5, tail_t);
    cv.stroke(&tail, look.fur, 11.8, tail_t);
    // 尾尖一截深色虎斑梢。
    let mut tip = PathBuilder::new();
    let (mx, my) = ((c2x + tx) * 0.5, (c2y + ty) * 0.5);
    tip.move_to(mx, my);
    tip.line_to(tx, ty);
    if let Some(tip) = tip.finish() {
        cv.stroke(&tip, look.stripe, 11.5, tail_t);
    }
    Some(())
}

fn draw_far_legs(cv: &mut Canvas, pose: &Pose, look: &Look, body_t: Transform) -> Option<()> {
    for i in [1, 3] {
        let x = LEG_X[i] + pose.leg_dx[i];
        let lift = pose.leg_lift[i];
        let leg = canvas::rounded_rect(x, GROUND - 48.0 - lift, x + LEG_W, GROUND - lift, 7.2)?;
        cv.outlined(&leg, look.far, look.outline, LINE, body_t);
        if let Some(mitten) = canvas::oval(
            x + 2.0,
            GROUND - lift - 8.5,
            x + LEG_W - 2.0,
            GROUND - lift - 1.2,
        ) {
            cv.fill(&mitten, look.cream, body_t);
        }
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
    // 有机叶形双耳在头后绘制，头轮廓盖住耳根。
    let ears = [
        ((94.0, 56.0), (121.0, 36.0), (94.0, 14.0), -1.0, pose.ear_l),
        ((133.0, 34.0), (162.0, 50.0), (156.0, 11.0), 1.0, pose.ear_r),
    ];
    for (a, b, tip, outward, tilt) in ears {
        let pivot = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let ear_t = head.rotated(pivot, tilt);
        let outer = ear_path(a, b, tip, outward)?;
        cv.outlined(&outer, look.fur, look.outline, LINE, ear_t);
    }
    let inners = [
        (
            (101.0, 51.0),
            (117.0, 39.0),
            (100.0, 23.0),
            -0.6,
            pose.ear_l,
        ),
        ((138.0, 38.0), (154.0, 48.0), (151.0, 20.0), 0.6, pose.ear_r),
    ];
    for (a, b, tip, outward, tilt) in inners {
        let pivot = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let ear_t = head.rotated(pivot, tilt);
        let inner = ear_path(a, b, tip, outward)?;
        cv.fill(&inner, look.pink, ear_t);
        // 耳根一撮浅色绒毛
        if let Some(tuft) = canvas::oval(pivot.0 - 4.5, pivot.1 - 2.5, pivot.0 + 4.5, pivot.1 + 3.5)
        {
            cv.fill(&tuft, look.cream, ear_t);
        }
    }

    let head_contour = head_contour_path()?;
    cv.outlined(&head_contour, look.fur, look.outline, LINE, head_t);
    // 额头三道微弧虎斑 + 两侧面颊浅纹，裁在头轮廓内。
    let mut hb = PathBuilder::new();
    for (x, len) in [(117.0, 12.0), (129.0, 14.5), (141.0, 12.0)] {
        hb.move_to(x - 0.8, 33.5);
        hb.quad_to(x + 0.6, 33.5 + len * 0.55, x - 0.4, 33.5 + len);
    }
    // 两侧面颊虎斑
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

/// 三层猫眼：纯白眼白 -> `look.eye` 虹膜环 -> 纯黑瞳孔 -> 双高光。
fn draw_face(
    cv: &mut Canvas,
    pose: &Pose,
    look: &Look,
    head_t: Transform,
    gaze: (f32, f32),
) -> Option<()> {
    let pupil_color = Color::from_rgba8(PUPIL_RGBA[0], PUPIL_RGBA[1], PUPIL_RGBA[2], PUPIL_RGBA[3]);
    let sides = [(117.0, pose.eye_l, -1.0f32), (151.0, pose.eye_r, 1.0f32)];
    for (ex, side, dir) in sides {
        let ey = 66.0;
        let open = (pose.eye_open * side).clamp(0.0, 1.0);
        if open < 0.12 {
            let mut pb = PathBuilder::new();
            pb.move_to(ex - 9.5, ey - 0.5);
            pb.quad_to(ex, ey + 7.0, ex + 9.5, ey - 0.5);
            let closed = pb.finish()?;
            cv.stroke(&closed, look.outline, 2.4, head_t);
            continue;
        }
        let ry = 12.2 * open;
        let white = canvas::oval(ex - 10.0, ey - ry, ex + 10.0, ey + ry)?;
        cv.outlined(
            &white,
            Color::from_rgba8(255, 255, 255, 255),
            look.outline,
            1.6,
            head_t,
        );

        // 虹膜与纯黑瞳孔一起随视线偏移，裁在眼白里。
        let (px, py) = (ex + gaze.0 * 3.2, ey + gaze.1 * 2.5);
        let iris = canvas::oval(px - 8.6, py - 11.2 * open, px + 8.6, py + 11.2 * open)?;
        let iris_glow = canvas::oval(px - 5.8, py + 2.4 * open, px + 5.8, py + 9.2 * open);
        let pupil = canvas::oval(px - 5.0, py - 8.0 * open, px + 5.0, py + 8.0 * open)?;
        let gloss_big = canvas::oval(px - 4.8, py - 7.4 * open, px - 0.8, py - 2.8 * open)?;
        let gloss_small = canvas::oval(px + 2.2, py + 2.8 * open, px + 4.4, py + 5.0 * open)?;
        cv.clipped(&white, head_t, |layer| {
            // 1. 虹膜色环
            layer.fill(&iris, look.eye, Transform::identity());
            if let Some(glow) = &iris_glow {
                layer.fill(
                    glow,
                    Color::from_rgba8(255, 255, 255, 64),
                    Transform::identity(),
                );
            }
            // 2. 纯黑瞳孔
            layer.fill(&pupil, pupil_color, Transform::identity());
            // 3. 灵动双高光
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

        // 上眼睑轻柔加粗，让眼神自然有神而不显生硬。
        let mut lash = PathBuilder::new();
        lash.move_to(ex - 9.8, ey - ry * 0.2);
        lash.quad_to(ex, ey - ry * 1.12, ex + 9.8, ey - ry * 0.2);
        lash.move_to(ex + dir * 9.6, ey - ry * 0.22);
        lash.line_to(ex + dir * 10.8, ey - ry * 0.42);
        if let Some(lash) = lash.finish() {
            cv.stroke(&lash, look.outline, 2.2, head_t);
        }
    }

    // 软粉小鼻头 + 鼻尖微高光
    let nose = canvas::rounded_tri((129.5, 77.5), (138.5, 77.5), (134.0, 83.2), 2.1)?;
    cv.outlined(&nose, rgb(0xF0_8A_7E), look.outline, 1.7, head_t);
    if let Some(dot) = canvas::oval(131.5, 78.4, 134.0, 79.8) {
        cv.fill(&dot, Color::from_rgba8(255, 255, 255, 180), head_t);
    }

    // 柔和 ω 微笑嘴
    let mut mb = PathBuilder::new();
    mb.move_to(134.0, 83.6);
    mb.quad_to(129.0, 91.0, 123.0, 86.2);
    mb.move_to(134.0, 83.6);
    mb.quad_to(139.0, 91.0, 145.0, 86.2);
    let mouth = mb.finish()?;
    cv.stroke(&mouth, look.outline, 1.8, head_t);

    // 暖粉腮红
    let blush = rgba(0xF7_9A_94, (118.0 * pose.blush).max(0.0) as u8);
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

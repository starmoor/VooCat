//! 可拨动滚动毛线球动态视觉原语（ID-49）：旋转毛线纹路、起伏拖尾、落地弹跳微压扁与拨动运动弧线。

use tiny_skia::{Color, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    cat::{Look, rgb, rgba},
};

/// 可拨动滚动毛线球的视觉绘制参数（供 ID-49 物理状态机直连与离线预览复用）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RollingYarnStyle {
    /// 毛线球中心坐标（逻辑像素）。
    pub center: (f32, f32),
    /// 毛线球半径（逻辑像素，默认 `15.0`）。
    pub radius: f32,
    /// 累计滚动角度（弧度；正值顺时针滚向右，负值逆时针滚向左）。
    pub roll_rad: f32,
    /// 水平滚动速度归一化强度（`-1.0..=1.0`，决定拖尾伸展与拨动弧线方向/强度）。
    pub velocity_x: f32,
    /// 落地弹跳微压扁系数（`0.0..=1.0`；`0.0` 为正圆，`> 0` 呈横向微宽、纵向微扁弹性形变）。
    pub bounce_squash: f32,
    /// 球底离地高度（逻辑像素，`>= 0.0`，用于拉开接地软影并随高度淡化阴影）。
    pub height_above_ground: f32,
    /// 毛线主色十六进制（默认温暖珊瑚粉 `0xE8_7A_82`）。
    pub color_hex: u32,
}

impl RollingYarnStyle {
    /// 按中心位置与滚动角构造默认珊瑚粉滚动毛线球样式。
    pub const fn new(center: (f32, f32), roll_rad: f32) -> Self {
        Self {
            center,
            radius: 15.0,
            roll_rad,
            velocity_x: 0.0,
            bounce_squash: 0.0,
            height_above_ground: 0.0,
            color_hex: 0xE8_7A_82,
        }
    }

    /// 设置归一化水平速度（自动用于拖尾与运动弧线）。
    pub const fn with_velocity(mut self, velocity_x: f32) -> Self {
        self.velocity_x = velocity_x;
        self
    }

    /// 设置落地弹跳微压扁系数与离地高度。
    pub const fn with_bounce(mut self, bounce_squash: f32, height_above_ground: f32) -> Self {
        self.bounce_squash = bounce_squash;
        self.height_above_ground = height_above_ground;
        self
    }
}

/// 在画布 `origin` 偏移处绘制带滚动纹路、拖尾与弹跳微压扁的动态毛线球。
///
/// 任何关键浮点参数非有限或半径非法时安全返回 `false` 且不绘制。
pub fn draw_rolling_yarn_ball(
    cv: &mut Canvas,
    look: &Look,
    style: RollingYarnStyle,
    origin: (f32, f32),
) -> bool {
    if !is_finite_pair(style.center)
        || !is_finite_pair(origin)
        || !style.radius.is_finite()
        || !style.roll_rad.is_finite()
        || !style.velocity_x.is_finite()
        || !style.bounce_squash.is_finite()
        || !style.height_above_ground.is_finite()
        || style.radius <= 0.5
    {
        return false;
    }

    let r = style.radius.clamp(6.0, 32.0);
    let vx = style.velocity_x.clamp(-1.0, 1.0);
    let speed = vx.abs();
    let dir = if vx < -0.04 { -1.0 } else { 1.0 };
    let squash = style.bounce_squash.clamp(0.0, 1.0);
    let lift = style.height_above_ground.clamp(0.0, 64.0);
    let (cx, cy) = style.center;
    let ground_y = cy + r + lift;
    let base_t = Transform::from_translate(origin.0, origin.1);

    let main_col = rgb(style.color_hex);
    let hi_col = tint_color(style.color_hex, 0.42, 145);
    let shade_col = shade_color(style.color_hex, 0.28, 105);
    let strand_dark = shade_color(style.color_hex, 0.48, 165);
    let strand_light = tint_color(style.color_hex, 0.58, 130);

    // 1. 接地软影（随离地高度收缩变淡，落地压扁时微幅展宽）
    let lift_k = (1.0 - lift / 48.0).clamp(0.35, 1.0);
    let sh_rx = r * (1.12 + 0.14 * squash) * lift_k;
    let sh_ry = r * 0.30 * lift_k;
    let sh_alpha = (50.0 * lift_k).round().clamp(16.0, 56.0) as u8;
    if let Some(shadow) = canvas::oval(
        cx - sh_rx,
        ground_y - sh_ry * 0.8,
        cx + sh_rx,
        ground_y + sh_ry * 1.1,
    ) {
        cv.fill(&shadow, rgba(0x2A_20_1A, sh_alpha), base_t);
    }

    // 2. 球后拖出的柔和弯曲线尾（随滚动角轻轻起伏，高速拨动时舒展拉长）
    draw_trailing_yarn(
        cv,
        look,
        (cx, cy),
        r,
        dir,
        speed,
        style.roll_rad,
        ground_y,
        main_col,
        base_t,
    );

    // 3. 落地弹跳微压扁形变矩阵（锚定球底，避免压扁时悬空感）
    let sx = 1.0 + 0.14 * squash;
    let sy = 1.0 - 0.14 * squash;
    let bottom_y = cy + r;
    let ball_t = Transform::from_translate(-cx, -bottom_y)
        .post_scale(sx, sy)
        .post_translate(cx, bottom_y)
        .post_concat(base_t);

    // 4. 立体毛线球主体与随滚动相位旋转的交错缠绕线簇
    let Some(ball) = PathBuilder::from_circle(cx, cy, r) else {
        return false;
    };
    cv.outlined(&ball, main_col, look.outline, 2.2, ball_t);

    let deg = style.roll_rad.to_degrees();
    let rot = Transform::from_translate(-cx, -cy)
        .post_rotate(deg)
        .post_translate(cx, cy);
    cv.clipped(&ball, ball_t, |layer| {
        // 固定方向柔光与暗部体积感（不随球旋转，保持场景统一受光）
        if let Some(hi) = PathBuilder::from_circle(cx - r * 0.30, cy - r * 0.30, r * 0.58) {
            layer.fill(&hi, hi_col, Transform::identity());
        }
        if let Some(sh) = PathBuilder::from_circle(cx + r * 0.42, cy + r * 0.42, r * 0.68) {
            layer.fill(&sh, shade_col, Transform::identity());
        }

        // 三组交错缠绕毛线纹路，随滚动角真实旋转
        let mut dark_strands = PathBuilder::new();
        for f in [-0.46f32, -0.10, 0.26, 0.60] {
            let dy = r * f;
            dark_strands.move_to(cx - r * 1.1, cy + dy);
            dark_strands.quad_to(cx, cy + dy - r * 0.34, cx + r * 1.1, cy + dy + r * 0.10);
        }
        for f in [-0.44f32, 0.04, 0.48] {
            let dx = r * f;
            dark_strands.move_to(cx + dx, cy - r * 1.1);
            dark_strands.quad_to(cx + dx + r * 0.34, cy, cx + dx - r * 0.14, cy + r * 1.1);
        }
        if let Some(st) = dark_strands.finish() {
            layer.stroke(&st, strand_dark, 1.45, rot);
        }

        let mut light_strands = PathBuilder::new();
        for f in [-0.28f32, 0.18] {
            let d = r * f;
            light_strands.move_to(cx - r * 0.95, cy + d + r * 0.25);
            light_strands.quad_to(cx, cy + d - r * 0.20, cx + r * 0.95, cy + d - r * 0.28);
        }
        if let Some(ls) = light_strands.finish() {
            layer.stroke(&ls, strand_light, 1.15, rot);
        }

        // 随球转动的小毛线结印记，让滚动转速一眼可辨
        if let Some(knot) = canvas::oval(cx + r * 0.18, cy - r * 0.48, cx + r * 0.46, cy - r * 0.26)
        {
            layer.stroke(&knot, strand_dark, 1.25, rot);
        }
    });

    // 5. 拨动滚动时的克制运动弧线与微尘
    if speed > 0.16 {
        draw_motion_arcs(cv, (cx, cy), r, dir, speed, ground_y, base_t);
    }

    true
}

#[allow(clippy::too_many_arguments)]
fn draw_trailing_yarn(
    cv: &mut Canvas,
    look: &Look,
    center: (f32, f32),
    r: f32,
    dir: f32,
    speed: f32,
    roll_rad: f32,
    ground_y: f32,
    main_col: Color,
    t: Transform,
) {
    let (cx, cy) = center;
    let tail_len = r * (1.85 + 0.95 * speed);
    let wave = (roll_rad * 1.4).sin() * (2.6 + 2.4 * speed);
    let start_x = cx - dir * r * 0.62;
    let start_y = (cy + r * 0.78).min(ground_y - 1.0);
    let c1x = cx - dir * (r * 0.85 + tail_len * 0.36);
    let c1y = (ground_y + 1.5 + wave).min(ground_y + 5.5);
    let c2x = cx - dir * (r * 0.85 + tail_len * 0.72);
    let c2y = ground_y - 6.5 - wave * 0.8;
    let end_x = cx - dir * (r * 0.85 + tail_len);
    let end_y = ground_y - 1.5 + wave * 0.35;

    let mut tail = PathBuilder::new();
    tail.move_to(start_x, start_y);
    tail.cubic_to(c1x, c1y, c2x, c2y, end_x, end_y);
    if let Some(tp) = tail.finish() {
        cv.stroke(&tp, look.outline, 4.0, t);
        cv.stroke(&tp, main_col, 2.1, t);
    }
}

fn draw_motion_arcs(
    cv: &mut Canvas,
    center: (f32, f32),
    r: f32,
    dir: f32,
    speed: f32,
    ground_y: f32,
    t: Transform,
) {
    let (cx, cy) = center;
    let k = ((speed - 0.16) / 0.84).clamp(0.0, 1.0);
    let alpha = (95.0 + 115.0 * k).round() as u8;
    let arc_col = rgba(0x8C_6F_62, alpha);

    // 球后两条柔和运动弧线
    let mut arcs = PathBuilder::new();
    let x1 = cx - dir * (r + 5.5);
    arcs.move_to(x1, cy - r * 0.52);
    arcs.quad_to(
        x1 - dir * (5.5 + 3.0 * k),
        cy - r * 0.08,
        x1 - dir * 1.5,
        cy + r * 0.36,
    );

    let x2 = cx - dir * (r + 11.5);
    arcs.move_to(x2, cy - r * 0.32);
    arcs.quad_to(
        x2 - dir * (4.0 + 2.5 * k),
        cy - r * 0.02,
        x2 - dir * 1.0,
        cy + r * 0.24,
    );
    if let Some(ap) = arcs.finish() {
        cv.stroke(&ap, arc_col, 1.5, t);
    }

    // 球底轻扬的一小团柔尘
    if let Some(puff) =
        PathBuilder::from_circle(cx - dir * (r * 0.92), ground_y - 3.5, 2.1 + 1.1 * k)
    {
        cv.fill(&puff, rgba(0xF6_EC_DF, (150.0 * k) as u8), t);
    }
}

fn tint_color(hex: u32, amount: f32, alpha: u8) -> Color {
    let r = ((hex >> 16) & 0xFF) as f32;
    let g = ((hex >> 8) & 0xFF) as f32;
    let b = (hex & 0xFF) as f32;
    let mix = |c: f32| (c + (255.0 - c) * amount).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(mix(r), mix(g), mix(b), alpha)
}

fn shade_color(hex: u32, amount: f32, alpha: u8) -> Color {
    let r = ((hex >> 16) & 0xFF) as f32;
    let g = ((hex >> 8) & 0xFF) as f32;
    let b = (hex & 0xFF) as f32;
    let mix = |c: f32| (c * (1.0 - amount)).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(mix(r), mix(g), mix(b), alpha)
}

fn is_finite_pair((x, y): (f32, f32)) -> bool {
    x.is_finite() && y.is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_opaque(cv: Canvas) -> usize {
        cv.into_frame()
            .rgba
            .chunks_exact(4)
            .filter(|px| px[3] > 0)
            .count()
    }

    #[test]
    fn rolling_yarn_guards_non_finite_and_invalid_radius() {
        let look = Look::orange();
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        assert!(!draw_rolling_yarn_ball(
            &mut cv,
            &look,
            RollingYarnStyle::new((f32::NAN, 120.0), 0.5),
            (0.0, 0.0),
        ));
        assert!(!draw_rolling_yarn_ball(
            &mut cv,
            &look,
            RollingYarnStyle {
                radius: 0.0,
                ..RollingYarnStyle::new((96.0, 120.0), 0.5)
            },
            (0.0, 0.0),
        ));
        assert!(!draw_rolling_yarn_ball(
            &mut cv,
            &look,
            RollingYarnStyle::new((96.0, 120.0), f32::INFINITY),
            (0.0, 0.0),
        ));
        assert_eq!(count_opaque(cv), 0);
    }

    #[test]
    fn rolling_yarn_renders_and_changes_across_roll_and_bounce() {
        let look = Look::orange();
        let mut cv_a = Canvas::new(192, 192, 1.0).unwrap();
        let mut cv_b = Canvas::new(192, 192, 1.0).unwrap();

        assert!(draw_rolling_yarn_ball(
            &mut cv_a,
            &look,
            RollingYarnStyle::new((104.0, 118.0), 0.35)
                .with_velocity(0.65)
                .with_bounce(0.0, 4.0),
            (0.0, 0.0),
        ));
        assert!(draw_rolling_yarn_ball(
            &mut cv_b,
            &look,
            RollingYarnStyle::new((104.0, 118.0), 2.10)
                .with_velocity(-0.75)
                .with_bounce(0.55, 0.0),
            (0.0, 0.0),
        ));

        let fa = cv_a.into_frame();
        let fb = cv_b.into_frame();
        let da = fa.diagnostics();
        let db = fb.diagnostics();
        assert!(!da.empty && !da.is_clipped, "向右滚动帧应可见且无裁切");
        assert!(!db.empty && !db.is_clipped, "向左落地压扁帧应可见且无裁切");
        assert_ne!(fa.rgba, fb.rgba, "不同滚动角与速度应产生不同像素");
    }
}

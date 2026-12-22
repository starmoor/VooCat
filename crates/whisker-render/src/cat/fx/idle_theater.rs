//! 趣味闲置微剧场视觉原语（ID-87）：预乘 Alpha 安全、高 DPI 矢量绘制打呼噜吹泡泡与盘旋小飞虫两款轻喜剧特效。

use std::f32::consts::TAU;

use tiny_skia::{PathBuilder, Transform};

use crate::canvas::Canvas;

use super::super::rgba;

/// 趣味闲置微剧场视觉特效种类（无文案、零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdleTheaterKind {
    /// 打呼噜吹泡泡：鼻尖周期性膨胀/微颤，末尾轻爆破散开小水珠。
    SleepBubble,
    /// 盘旋小飞虫：猫上方安全活动区沿 8 字弧线轻盈盘旋，薄翼振翅并带柔和虚线尾迹。
    TinyBug,
}

/// 趣味闲置微剧场绘制参数（坐标为 `192×192` 猫逻辑画布坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IdleTheaterSpec {
    pub kind: IdleTheaterKind,
    /// 归一化周期相位（任意有限值，内部取 `rem_euclid(1.0)`）。
    pub phase: f32,
    /// 基准锚点 X（`192×192` 猫画布坐标）。
    pub anchor_x: f32,
    /// 基准锚点 Y（`192×192` 猫画布坐标）。
    pub anchor_y: f32,
    /// 可见度倍率 `0.0..=1.0`（`<= 0.005` 时不绘制）。
    pub intensity: f32,
}

impl IdleTheaterSpec {
    /// 按种类与相位构造默认锚点（安全区内不遮挡猫脸与气泡）。
    pub const fn new(kind: IdleTheaterKind, phase: f32) -> Self {
        let (anchor_x, anchor_y) = match kind {
            IdleTheaterKind::SleepBubble => (126.0, 96.0),
            IdleTheaterKind::TinyBug => (138.0, 46.0),
        };
        Self {
            kind,
            phase,
            anchor_x,
            anchor_y,
            intensity: 1.0,
        }
    }

    /// 自定义基准锚点。
    pub const fn with_anchor(mut self, anchor_x: f32, anchor_y: f32) -> Self {
        self.anchor_x = anchor_x;
        self.anchor_y = anchor_y;
        self
    }
}

/// 在画布 `origin` 偏移处绘制趣味闲置微剧场特效；任何关键浮点非有限或强度过低时安全返回 `false`。
pub fn draw_idle_theater(cv: &mut Canvas, spec: IdleTheaterSpec, origin: (f32, f32)) -> bool {
    if !spec.phase.is_finite()
        || !spec.anchor_x.is_finite()
        || !spec.anchor_y.is_finite()
        || !spec.intensity.is_finite()
        || !origin.0.is_finite()
        || !origin.1.is_finite()
        || spec.intensity <= 0.005
    {
        return false;
    }

    let phase = spec.phase.rem_euclid(1.0);
    let alpha = spec.intensity.clamp(0.0, 1.0);
    let t = Transform::from_translate(origin.0, origin.1);

    match spec.kind {
        IdleTheaterKind::SleepBubble => {
            let ax = spec.anchor_x.clamp(28.0, 164.0);
            let ay = spec.anchor_y.clamp(28.0, 162.0);
            draw_sleep_bubble(cv, (ax, ay), phase, alpha, t);
        }
        IdleTheaterKind::TinyBug => {
            // 活动区限制在猫上方安全带（y >= 26），绝不侵入气泡或遮挡猫脸
            let ax = spec.anchor_x.clamp(42.0, 150.0);
            let ay = spec.anchor_y.clamp(28.0, 74.0);
            draw_tiny_bug(cv, (ax, ay), phase, alpha, t);
        }
    }
    true
}

/// 打呼噜吹泡泡：膨胀期（`0.0..=0.88`）呈圆润半透明高光泡泡，爆破期（`> 0.88`）散出微水珠粒子。
fn draw_sleep_bubble(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let (ax, ay) = anchor;
    if phase <= 0.88 {
        let u = (phase / 0.88).clamp(0.0, 1.0);
        // 缓出膨胀并在末段带呼吸微颤
        let ease = 1.0 - (1.0 - u).powf(2.2);
        let wobble = (phase * TAU * 4.5).sin() * 0.55 * u;
        let r = (2.6 + 8.6 * ease + wobble * 0.45).clamp(2.2, 13.0);
        let cx = (ax + r * 0.72).clamp(18.0, 174.0);
        let cy = (ay - r * 0.42 + wobble * 0.35).clamp(18.0, 174.0);

        if let Some(body) = PathBuilder::from_circle(cx, cy, r) {
            cv.fill(&body, rgba(0xE8_F5_FF, (92.0 * alpha) as u8), t);
            cv.stroke(&body, rgba(0x5E_78_92, (165.0 * alpha) as u8), 1.35, t);
        }
        // 内层柔和冷白反光弧
        let mut rim = PathBuilder::new();
        let hr = r * 0.62;
        rim.move_to(cx - hr * 0.85, cy - hr * 0.15);
        rim.quad_to(
            cx - hr * 0.55,
            cy - hr * 0.90,
            cx + hr * 0.15,
            cy - hr * 0.82,
        );
        if let Some(arc) = rim.finish() {
            cv.stroke(&arc, rgba(0xFF_FF_FF, (215.0 * alpha) as u8), 1.45, t);
        }
        // 小高光圆点
        if let Some(dot) =
            PathBuilder::from_circle(cx + r * 0.32, cy + r * 0.28, (r * 0.14).max(0.8))
        {
            cv.fill(&dot, rgba(0xFF_FF_FF, (160.0 * alpha) as u8), t);
        }
    } else {
        // 爆破期：8 颗水珠沿辐射方向散开并迅速淡出
        let burst = ((phase - 0.88) / 0.12).clamp(0.0, 1.0);
        let fade = (1.0 - burst) * alpha;
        if fade <= 0.02 {
            return;
        }
        let cx = (ax + 8.0).clamp(24.0, 168.0);
        let cy = (ay - 4.5).clamp(24.0, 168.0);
        for i in 0..7 {
            let ang = (i as f32 / 7.0) * TAU + 0.25;
            let dist = 9.0 + burst * 11.5;
            let px = (cx + ang.cos() * dist).clamp(8.0, 184.0);
            let py = (cy + ang.sin() * dist).clamp(8.0, 184.0);
            let dr = (1.9 - burst * 0.9).max(0.7);
            if let Some(drop) = PathBuilder::from_circle(px, py, dr) {
                cv.fill(&drop, rgba(0xDF_F2_FF, (215.0 * fade) as u8), t);
                cv.stroke(&drop, rgba(0x5B_76_90, (145.0 * fade) as u8), 0.75, t);
            }
        }
    }
}

/// 盘旋小飞虫：沿 8 字 Lissajous 轨迹飞行，身后留 5 点柔和尾迹，半透明薄翼高频振翅。
fn draw_tiny_bug(cv: &mut Canvas, anchor: (f32, f32), phase: f32, alpha: f32, t: Transform) {
    let pos_at = |p: f32| -> (f32, f32) {
        let th = p * TAU;
        let x = (anchor.0 + th.sin() * 20.0).clamp(18.0, 174.0);
        let y = (anchor.1 + (th * 2.0).sin() * 8.5).clamp(16.0, 96.0);
        (x, y)
    };

    // 柔和虚线尾迹（由近到远渐淡渐小）
    for step in 1..=5 {
        let trail_p = (phase - step as f32 * 0.032).rem_euclid(1.0);
        let (tx, ty) = pos_at(trail_p);
        let k = 1.0 - (step as f32 / 6.0);
        if let Some(dot) = PathBuilder::from_circle(tx, ty, 0.8 + k * 0.75) {
            cv.fill(&dot, rgba(0x8E_80_74, (120.0 * k * alpha) as u8), t);
        }
    }

    let (bx, by) = pos_at(phase);
    let flap = (phase * TAU * 18.0).sin().abs();
    let wing_span = 2.6 + flap * 2.4;

    // 两侧半透明薄翼
    for side in [-1.0f32, 1.0] {
        if let Some(wing) = PathBuilder::from_circle(
            (bx + side * (1.8 + flap * 0.9)).clamp(8.0, 184.0),
            (by - 2.3 - flap * 0.6).clamp(8.0, 184.0),
            wing_span * 0.62,
        ) {
            cv.fill(&wing, rgba(0xEE_F4_FA, (175.0 * alpha) as u8), t);
            cv.stroke(&wing, rgba(0x5C_62_6C, (130.0 * alpha) as u8), 0.75, t);
        }
    }

    // 圆润深棕小虫身与暖金尾点
    if let Some(body) = PathBuilder::from_circle(bx, by, 2.3) {
        cv.fill(&body, rgba(0x4E_40_36, (235.0 * alpha) as u8), t);
    }
    if let Some(glow) = PathBuilder::from_circle(bx, by + 0.5, 1.0) {
        cv.fill(&glow, rgba(0xFF_E0_82, (220.0 * alpha) as u8), t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_premultiplied_and_unclipped(frame: &crate::frame::Frame, label: &str) {
        let diag = frame.diagnostics();
        assert!(!diag.empty, "{label} 应产生可见像素");
        assert!(!diag.is_clipped, "{label} 不应触碰画布边界裁切");
        for px in frame.rgba.chunks_exact(4) {
            assert!(
                px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                "{label} 存在预乘越界像素：{px:?}"
            );
        }
    }

    #[test]
    fn idle_theater_guards_nan_inf_and_zero_intensity() {
        let mut cv = Canvas::new(192, 192, 1.0).unwrap();
        assert!(!draw_idle_theater(
            &mut cv,
            IdleTheaterSpec::new(IdleTheaterKind::SleepBubble, f32::NAN),
            (0.0, 0.0),
        ));
        assert!(!draw_idle_theater(
            &mut cv,
            IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.4).with_anchor(f32::INFINITY, 40.0),
            (0.0, 0.0),
        ));
        assert!(!draw_idle_theater(
            &mut cv,
            IdleTheaterSpec {
                intensity: 0.0,
                ..IdleTheaterSpec::new(IdleTheaterKind::TinyBug, 0.3)
            },
            (0.0, 0.0),
        ));
        let frame = cv.into_frame();
        assert!(frame.diagnostics().empty);
    }

    #[test]
    fn sleep_bubble_inflation_and_burst_are_premultiplied_and_distinct() {
        let mut cv_small = Canvas::new(192, 192, 1.0).unwrap();
        let mut cv_big = Canvas::new(192, 192, 1.0).unwrap();
        let mut cv_burst = Canvas::new(192, 192, 1.0).unwrap();
        assert!(draw_idle_theater(
            &mut cv_small,
            IdleTheaterSpec::new(IdleTheaterKind::SleepBubble, 0.10),
            (0.0, 0.0),
        ));
        assert!(draw_idle_theater(
            &mut cv_big,
            IdleTheaterSpec::new(IdleTheaterKind::SleepBubble, 0.78),
            (0.0, 0.0),
        ));
        assert!(draw_idle_theater(
            &mut cv_burst,
            IdleTheaterSpec::new(IdleTheaterKind::SleepBubble, 0.93),
            (0.0, 0.0),
        ));
        let f_small = cv_small.into_frame();
        let f_big = cv_big.into_frame();
        let f_burst = cv_burst.into_frame();
        assert_premultiplied_and_unclipped(&f_small, "SleepBubble 初期");
        assert_premultiplied_and_unclipped(&f_big, "SleepBubble 膨胀期");
        assert_premultiplied_and_unclipped(&f_burst, "SleepBubble 爆破期");
        assert_ne!(f_small.rgba, f_big.rgba);
        assert_ne!(f_big.rgba, f_burst.rgba);
    }

    #[test]
    fn tiny_bug_figure_eight_animates_safely_across_phases() {
        let mut frames = Vec::new();
        for p in [0.0f32, 0.25, 0.55, 0.85] {
            let mut cv = Canvas::new(192, 192, 1.0).unwrap();
            assert!(draw_idle_theater(
                &mut cv,
                IdleTheaterSpec::new(IdleTheaterKind::TinyBug, p),
                (0.0, 0.0),
            ));
            let f = cv.into_frame();
            assert_premultiplied_and_unclipped(&f, "TinyBug");
            frames.push(f.rgba);
        }
        assert_ne!(frames[0], frames[1]);
        assert_ne!(frames[1], frames[2]);
        assert_ne!(frames[2], frames[3]);
    }
}

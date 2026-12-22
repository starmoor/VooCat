//! 默认猫的地面扬尘、项圈、晕眩漩涡眼/星环、连续张嘴、激光红点/扑击尘土、氛围情绪粒子、桌面微天气、晒太阳/抓板、肉垫爪印与暖绒猫窝微特效绘制。
//!
//! 子模块导航：连续张嘴与卷舌绘制 `mouth`，晕眩漩涡眼与星环绘制 `dizzy`，激光红点与扑击尘土原语 `laser_dust`，克制氛围情绪粒子 `ambient`，桌面微天气视觉层 `weather`，晒太阳光斑与抓板木屑 `sunbath`，踩踩肉垫爪印 `pawprints`，桌面暖绒猫窝 `nest`，趣味闲置微剧场 `idle_theater`，照顾仪式感与馋嘴特效 `ritual_fx`，轻庆祝彩屑特效 `celebration`，五档里程碑徽章 `milestone_badge`，拟猫声谱伴随微光 `mood_spark`，午间小憩与晚安柔光 `wind_down_glow`，晚安小台灯 `night_lamp`，温水杯热气微图标 `rest_cup`，久坐舒展弧光 `stretch_arc`，晨光叶尖晨露 `dew_drop`，早安小太阳 `morning_sun`，午间微风飘叶 `breeze_leaf`，黄昏晚霞小云朵 `dusk_cloud`。

mod ambient;
mod breeze_leaf;
mod celebration;
mod dew_drop;
mod dizzy;
mod dusk_cloud;
mod idle_theater;
mod laser_dust;
mod milestone_badge;
mod mood_spark;
mod morning_sun;
mod mouth;
mod nest;
mod night_lamp;
mod pawprints;
mod rest_cup;
mod ritual_fx;
mod stretch_arc;
mod sunbath;
mod weather;
mod wind_down_glow;

use super::*;

pub use ambient::{AmbientFxStyle, AmbientKind, draw_ambient_fx};
pub use breeze_leaf::{BreezeLeafSpec, draw_breeze_leaf};
pub use celebration::{CelebrationFxSpec, draw_celebration_fx};
pub use dew_drop::{DewDropSpec, draw_dew_drop};
pub(super) use dizzy::{draw_dizzy_eye, draw_dizzy_fx};
pub use dusk_cloud::{DuskCloudSpec, draw_dusk_cloud};
pub use idle_theater::{IdleTheaterKind, IdleTheaterSpec, draw_idle_theater};
pub use laser_dust::{LaserDotStyle, PounceDustStyle, draw_laser_dot, draw_pounce_dust};
pub use milestone_badge::{MilestoneBadgeSpec, MilestoneBadgeTier, draw_milestone_badge};
pub use mood_spark::{MoodSparkKind, MoodSparkSpec, draw_mood_spark};
pub use morning_sun::{MorningSunSpec, draw_morning_sun};
pub(super) use mouth::{draw_open_mouth, draw_open_mouth_with_tongue};
pub use nest::{CozyNestStyle, draw_cozy_nest_back, draw_cozy_nest_front};
pub use night_lamp::{NightLampSpec, draw_night_lamp};
pub use pawprints::{PawprintPalette, PawprintsStyle, draw_pawprints};
pub use rest_cup::{RestCupSpec, draw_rest_cup};
pub use ritual_fx::{RitualFxKind, RitualFxSpec, draw_ritual_fx};
pub use stretch_arc::{StretchArcSpec, draw_stretch_arc};
pub use sunbath::{ScratchSparksStyle, SunbathGlowStyle, draw_scratch_sparks, draw_sunbath_glow};
pub use weather::{WeatherFxKind, WeatherFxStyle, draw_weather_fx};
pub use wind_down_glow::{WindDownGlowMode, WindDownGlowSpec, draw_wind_down_glow};

/// 临时地面与落地扬尘特效：平时完全隐藏，落地/奔跑时浮现并在动画结束后柔和渐隐。
pub(super) fn draw_ground_fx(cv: &mut Canvas, rig: &RigPose, origin: (f32, f32)) {
    let t = Transform::from_translate(origin.0, origin.1);
    match rig.landing_surface {
        LandingSurface::Window => {
            if rig.ground_alpha > 0.01 {
                draw_window_landing_fx(cv, rig.ground_alpha.clamp(0.0, 1.0), t);
            }
            return;
        }
        LandingSurface::Ground => {}
    }
    if rig.ground_alpha > 0.01 {
        let a = rig.ground_alpha.clamp(0.0, 1.0);
        // 柔和的椭圆形虚拟地面台面 + 脚底接触阴影（浅色/深色桌面都清晰自然）
        if let Some(floor) = canvas::oval(24.0, 145.5, 168.0, 163.5) {
            cv.fill(&floor, rgba(0xC8_B8_A2, (145.0 * a) as u8), t);
            cv.stroke(&floor, rgba(0x6E_58_44, (135.0 * a) as u8), 1.8, t);
        }
        if let Some(shadow) = canvas::oval(46.0, 148.5, 146.0, 159.0) {
            cv.fill(&shadow, rgba(0x4A_36_26, (105.0 * a) as u8), t);
        }
    }
    if rig.landing_dust > 0.01 {
        let d = rig.landing_dust.clamp(0.0, 1.0);
        let spread = 1.0 - d;
        let fill_a = (d * 205.0) as u8;
        let rim_a = (d * 130.0) as u8;
        for side in [-1.0f32, 1.0] {
            for (reach, r) in [(36.0, 7.8), (52.0, 5.5), (65.0, 4.0)] {
                let cx = 96.0 + side * (reach + 16.0 * spread);
                let cy = 148.0 - 4.5 * spread - (r * 0.4);
                let rx = r * (1.2 + 0.45 * spread);
                let ry = r * (0.78 + 0.22 * spread);
                if let Some(puff) = canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry) {
                    cv.fill(&puff, rgba(0xF0_E4_D2, fill_a), t);
                    cv.stroke(&puff, rgba(0x9E_88_70, rim_a), 1.3, t);
                }
            }
        }
    }
}

/// 窗顶轻落特效：中性冷灰细接触影线、窗缘微高光与沿 `y <= 149.5` 向外轻散的对称轻触弧，无泥土与扬尘。
fn draw_window_landing_fx(cv: &mut Canvas, a: f32, t: Transform) {
    let spread = (1.0 - a).clamp(0.0, 1.0);
    // 1. 紧贴窗顶边缘的纤细中性冷灰接触阴影（y = 149.0..151.6）
    if let Some(hairline) = canvas::oval(54.0 - 4.0 * spread, 149.0, 138.0 + 4.0 * spread, 151.6) {
        cv.fill(&hairline, rgba(0x28_34_44, (132.0 * a) as u8), t);
    }
    // 2. 极细窗缘冷白高光条，强化“轻点在光滑玻璃/金属窗框上”的质感
    let mut hi = PathBuilder::new();
    hi.move_to(60.0 - 3.0 * spread, 149.2);
    hi.line_to(132.0 + 3.0 * spread, 149.2);
    if let Some(hi) = hi.finish() {
        cv.stroke(&hi, rgba(0xEE_F4_FA, (165.0 * a) as u8), 1.2, t);
    }
    // 3. 左右对称向外轻扩的冷白/青灰轻触弧线，严格落在 y <= 149.5 避免盖到窗内标题栏
    let arc_a = (a * 215.0) as u8;
    let rim_a = (a * 165.0) as u8;
    for side in [-1.0f32, 1.0] {
        for (base_x, span_x, lift_y, width) in [(42.0, 14.0, 8.5, 1.8), (57.0, 10.0, 5.5, 1.3)] {
            let x0 = 96.0 + side * (base_x + 15.0 * spread);
            let x1 = x0 + side * span_x;
            let cx = (x0 + x1) * 0.5;
            let mut pb = PathBuilder::new();
            pb.move_to(x0, 149.0);
            pb.quad_to(cx, 149.0 - lift_y - 3.0 * spread, x1, 149.4 - lift_y * 0.45);
            if let Some(arc) = pb.finish() {
                cv.stroke(&arc, rgba(0x46_5C_74, rim_a), width + 1.8, t);
                cv.stroke(&arc, rgba(0xF2_F8_FF, arc_a), width, t);
            }
        }
    }
}

/// 脖子上的装饰品/项圈（纯精致饰品模型，不渲染文字，可扩展更换不同款式）。
pub(super) fn draw_collar_rig(cv: &mut Canvas, rig: &RigPose, look: &Look, body_t: Transform) {
    // 项圈贴合在颈部与下巴下方之间，随低头/躺卧自然跟随
    let nx = rig.neck[0] * 0.45 + rig.head[0] * 0.55;
    let ny = rig.head[1] + 29.0;
    let red = rgb(0xD9_48_4F);
    let gold = rgb(0xF5_C5_4A);
    let gold_hi = rgb(0xFF_EE_A8);

    // 弧形红项圈带子
    let mut band = PathBuilder::new();
    band.move_to(nx - 21.0, ny - 4.0);
    band.quad_to(nx, ny + 8.5, nx + 21.0, ny - 4.0);
    if let Some(band) = band.finish() {
        cv.stroke(&band, look.outline, 9.2, body_t);
        cv.stroke(&band, red, 5.2, body_t);
    }

    match rig.collar {
        Collar::None => {}
        Collar::FishTag => {
            // 小金环 + 精致小鱼吊坠（不渲染文字）
            if let Some(ring) = PathBuilder::from_circle(nx + 1.0, ny + 5.5, 2.6) {
                cv.outlined(&ring, gold_hi, look.outline, 1.5, body_t);
            }
            let cy = ny + 12.2;
            let cx = nx + 1.0;
            let mut fish = PathBuilder::new();
            fish.move_to(cx - 7.5, cy - 3.6);
            fish.line_to(cx - 4.2, cy);
            fish.line_to(cx - 7.5, cy + 3.6);
            fish.quad_to(cx - 5.2, cy, cx - 7.5, cy - 3.6);
            fish.close();
            if let Some(tail) = fish.finish()
                && let Some(body) = canvas::oval(cx - 4.8, cy - 4.6, cx + 8.2, cy + 4.6)
            {
                cv.outlined_union(&[&tail, &body], gold, look.outline, 1.7, body_t);
            }
            if let Some(shine) = canvas::oval(cx - 1.5, cy - 3.0, cx + 4.0, cy - 1.0) {
                cv.fill(&shine, gold_hi, body_t);
            }
        }
        Collar::Bell => {
            if let Some(bell) = PathBuilder::from_circle(nx + 1.0, ny + 9.5, 5.2) {
                cv.outlined(&bell, gold, look.outline, 1.7, body_t);
            }
            if let Some(shine) = PathBuilder::from_circle(nx - 0.8, ny + 7.8, 1.6) {
                cv.fill(&shine, gold_hi, body_t);
            }
        }
        Collar::Bowtie => {
            let cx = nx + 1.0;
            let cy = ny + 5.0;
            if let (Some(l), Some(r), Some(mid)) = (
                canvas::rounded_tri((cx - 12.0, cy - 5.5), (cx - 12.0, cy + 5.5), (cx, cy), 2.0),
                canvas::rounded_tri((cx + 12.0, cy - 5.5), (cx + 12.0, cy + 5.5), (cx, cy), 2.0),
                PathBuilder::from_circle(cx, cy, 3.4),
            ) {
                cv.outlined_union(&[&l, &r, &mid], red, look.outline, 1.7, body_t);
            }
        }
    }
}

/// 趴着睡着时头上飘三串 z。
pub(super) fn draw_zzz(cv: &mut Canvas, head_t: Transform) -> Option<()> {
    for (i, (x, y, size)) in [(176.0, 30.0, 6.0), (186.0, 16.0, 4.5), (192.0, 5.0, 3.2)]
        .iter()
        .enumerate()
    {
        let bob = ((i as f32) * 2.1).sin() * 1.5;
        let mut pb = PathBuilder::new();
        pb.move_to(x - size, y + bob - size * 0.5);
        pb.line_to(x + size, y + bob - size * 0.5);
        pb.line_to(x - size, y + bob + size * 0.5);
        pb.line_to(x + size, y + bob + size * 0.5);
        if let Some(z) = pb.finish() {
            cv.stroke(&z, rgba(0x4A_33_24, 150), 1.8, head_t);
        }
    }
    Some(())
}

//! 开箱第二幕（惊慌逃跑）各运动子阶段的猫体姿态合成。

use super::super::*;

/// 将 `OnboardAct::Flee` 当前子阶段的姿态增量应用到 `p`。
pub(super) fn apply_flee_pose(state: &OnboardState, p: &mut Pose, sec: f32) {
    p.emotion = Emotion::Panic;
    if state.act_ms < FLEE_FREEZE_MS {
        // 落地瞬间惊恐炸毛弓背定住（汤姆猫式触电弹跳）
        let u = state.act_ms as f32 / FLEE_FREEZE_MS as f32;
        let hop = (u * std::f32::consts::PI).sin();
        p.mode = BodyMode::Stand;
        p.fur_puff = 1.0;
        p.spine_arch = 0.92;
        p.body_dy = -16.0 * hop;
        p.body_squash = 1.08 - 0.14 * u;
        p.ear_l = -26.0;
        p.ear_r = 26.0;
        p.eye_open = 1.0;
        p.pupil_scale = 0.28;
        p.mouth_open = 0.92;
        p.paw_spread = 1.0;
        p.tail_lift = 32.0;
        p.ground_alpha = 0.75;
        return;
    }

    let tired = state.flee.tired_ratio();
    match state.flee.motion_view() {
        flee::FleeMotionView::Crouch { progress } => {
            // 起跑/起跳前短暂压低重心蓄力，炸毛压耳、有地面影子。
            let c = (progress * std::f32::consts::FRAC_PI_2).sin();
            p.mode = BodyMode::Stand;
            p.body_squash = 1.0 - 0.18 * c;
            p.spine_arch = -0.25 * c;
            p.spine_stretch = -0.20 * c;
            p.body_dy = 5.5 * c;
            p.body_tilt = 5.0 * c;
            p.head_dy = 3.5 * c;
            p.leg_dx = [-5.0 * c, -4.0 * c, 5.0 * c, 4.0 * c];
            p.fur_puff = 1.0 - 0.15 * tired;
            p.ear_l = -26.0;
            p.ear_r = 26.0;
            p.eye_open = 1.0;
            p.pupil_scale = 0.30;
            p.mouth_open = 0.45 * (1.0 - 0.3 * tired);
            p.paw_spread = 0.90;
            p.tail_lift = 16.0;
            p.ground_alpha = 0.78;
            p.landing_dust = 0.15 * c;
        }
        flee::FleeMotionView::Sprint {
            speed_ratio,
            stride_phase,
        } => {
            // 贴地四足加速奔跑：步频与伸展随真实水平速度比例联动，贴地扬尘。
            let sp = speed_ratio.clamp(0.15, 1.0);
            let f1 = stride_phase.sin();
            let f2 = (stride_phase + 0.45).sin();
            let b1 = (stride_phase + std::f32::consts::PI).sin();
            let b2 = (stride_phase + std::f32::consts::PI + 0.45).sin();
            p.mode = BodyMode::Stand;
            p.leg_dx = [
                f1 * 13.0 * sp,
                f2 * 11.5 * sp,
                b1 * 13.0 * sp,
                b2 * 11.5 * sp,
            ];
            p.leg_lift = [
                f1.max(0.0) * 8.5 * sp,
                f2.max(0.0) * 7.5 * sp,
                b1.max(0.0) * 8.0 * sp,
                b2.max(0.0) * 7.0 * sp,
            ];
            p.fur_puff = 0.96 - 0.18 * tired;
            p.panic_run = (0.85 * sp * (1.0 - 0.45 * tired)).clamp(0.0, 1.0);
            p.spine_arch = -0.18 * f1 * sp;
            p.body_tilt = 6.5 * sp + 2.5 * f1 * sp;
            p.body_dy = -2.5 * f1.max(0.0) * sp;
            p.body_squash = 1.02 + 0.06 * f1.abs() * sp;
            p.spine_stretch = 0.42 * sp;
            p.limb_stretch = 0.36 * sp;
            p.neck_stretch = 0.28 * sp;
            p.ear_l = -25.0 + 4.0 * tired;
            p.ear_r = 22.0 - 4.0 * tired;
            p.eye_open = 1.0;
            p.pupil_scale = 0.34;
            p.mouth_open = (0.58 * sp * (1.0 - 0.35 * tired)).clamp(0.0, 1.0);
            p.paw_spread = 0.88;
            p.tail_lift = 14.0 - 4.0 * tired;
            p.tail_wag = (stride_phase * 0.5).sin() * 20.0 * sp;
            p.ground_alpha = 0.72;
            p.landing_dust = (0.48 * sp).clamp(0.12, 0.55);
        }
        flee::FleeMotionView::Skid {
            progress,
            intensity,
        } => {
            // 急刹滑停：前爪前伸撑地、身体后仰压低刹停，地面扬尘浓。
            let k = (1.0 - progress * 0.65).clamp(0.2, 1.0) * intensity.max(0.25);
            p.mode = BodyMode::Stand;
            p.body_tilt = -12.0 * k;
            p.body_squash = 1.0 - 0.14 * k;
            p.body_dy = 4.0 * k;
            p.spine_arch = 0.32 * k;
            p.leg_dx = [14.0 * k, 11.0 * k, -10.0 * k, -8.0 * k];
            p.leg_lift = [0.0; 4];
            p.fur_puff = 0.92 - 0.15 * tired;
            p.ear_l = -24.0;
            p.ear_r = 24.0;
            p.eye_open = 1.0;
            p.pupil_scale = 0.34;
            p.mouth_open = 0.40 * k;
            p.paw_spread = 1.0;
            p.tail_lift = 28.0 * k;
            p.tail_wag = (sec * 18.0).sin() * 14.0 * k;
            p.ground_alpha = 0.82;
            p.landing_dust = (0.85 * k).clamp(0.18, 0.90);
        }
        flee::FleeMotionView::Hop { air, climb } => {
            // 空中躲避弹跳：严格零地面影子；上升蹬伸仰身、下落参照 R11 Drop 四肢外展摆尾找平衡。
            let ascend = climb.max(0.0);
            let descend = (-climb).max(0.0);
            let apex = (1.0 - climb.abs()).max(0.0);
            let fresh = 1.0 - 0.35 * tired;
            p.mode = BodyMode::Stand;
            p.dangle = 0.0;
            p.leg_dx = [
                15.0 * ascend + 14.5 * descend + 8.0 * apex,
                12.5 * ascend + 12.0 * descend + 6.0 * apex,
                -17.0 * ascend - 13.5 * descend - 9.0 * apex,
                -14.5 * ascend - 11.0 * descend - 7.5 * apex,
            ];
            p.leg_lift = [
                16.0 * ascend + 2.5 * descend + 9.0 * apex,
                14.0 * ascend + 4.0 * descend + 8.0 * apex,
                10.0 * ascend + 5.5 * descend + 8.0 * apex,
                8.5 * ascend + 7.0 * descend + 7.0 * apex,
            ];
            p.fur_puff = 1.0 - 0.18 * tired;
            p.panic_run = (0.65 * (1.0 - 0.5 * tired) * (0.4 + 0.6 * air)).clamp(0.0, 1.0);
            p.spine_arch = -0.18 * ascend + 0.24 * apex + 0.20 * descend;
            p.body_tilt = -20.0 * ascend + (8.0 + (sec * 14.0).sin() * 3.0) * descend;
            p.body_dy = -4.0 * ascend - 2.0 * apex - 1.5 * descend;
            p.body_squash = 1.08 * ascend + 0.98 * (apex + descend);
            p.spine_stretch = (0.62 * ascend + 0.24 * apex) * fresh;
            p.limb_stretch = (0.68 * ascend + 0.48 * descend + 0.25 * apex) * fresh;
            p.neck_stretch = (0.38 * ascend + 0.18 * apex) * fresh;
            p.gaze_y = 0.72 * descend;
            p.ear_l = -24.0 + 4.0 * tired;
            p.ear_r = 22.0 - 4.0 * tired;
            p.eye_open = 1.0;
            p.pupil_scale = 0.36;
            p.mouth_open = 0.62 * (1.0 - 0.35 * tired);
            p.paw_spread = 0.95;
            p.tail_lift = 10.0 * ascend + 22.0 * apex + 36.0 * descend;
            p.tail_wag = (sec * 22.0).sin() * (16.0 * ascend + 46.0 * descend);
            p.ground_alpha = 0.0;
            p.landing_dust = 0.0;
        }
        flee::FleeMotionView::Land { progress } => {
            // 落地干脆压扁缓冲回弹 + 轻扬尘。
            let c = (progress * std::f32::consts::PI).sin().max(0.0);
            p.mode = BodyMode::Stand;
            p.body_squash = 1.0 - 0.22 * c;
            p.spine_stretch = -0.16 * c;
            p.body_dy = 6.0 * c;
            p.spine_arch = 0.28 * c;
            p.head_dy = 4.0 * c;
            p.fur_puff = 0.92 - 0.18 * tired;
            p.ear_l = -20.0;
            p.ear_r = 20.0;
            p.eye_open = 1.0;
            p.pupil_scale = 0.36;
            p.paw_spread = 0.65 * c;
            p.tail_lift = 14.0 * c;
            p.ground_alpha = 0.80;
            p.landing_dust = (1.0 - progress) * 0.65;
        }
        flee::FleeMotionView::Idle => {
            // 停步戒备或跑累喘气
            p.mode = BodyMode::Sit;
            p.eye_open = 1.0;
            p.pupil_scale = 0.38 + 0.14 * tired;
            p.tail_lift = -10.0;
            if state.flee.is_exhausted() {
                let pant = (sec * 11.0).sin();
                p.body_dx = (sec * 24.0).sin() * 1.1;
                p.body_squash = 0.90 + pant * 0.07;
                p.body_dy = pant.max(0.0) * 1.8;
                p.fur_puff = 0.70;
                p.mouth_open = 0.25 + 0.18 * pant.max(0.0);
                p.ear_l = -18.0;
                p.ear_r = 18.0;
            } else {
                p.body_dx = (sec * 46.0).sin() * 2.4;
                p.body_squash = 0.88;
                p.fur_puff = 0.90 - 0.15 * tired;
                p.mouth_open = 0.28 * (1.0 - tired);
                p.ear_l = -23.0;
                p.ear_r = 23.0;
            }
        }
    }
}

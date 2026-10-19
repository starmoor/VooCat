//! 退出演出状态机（`Depart`）：点托盘/窗口退出时播放约 1.35s 的小木门离场动画，并设 2.0s 硬超时兜底。

use std::f32::consts::TAU;

use crate::{
    pose::{BodyMode, Emotion, Pose},
    stage_prop::{PropKind, PropPhase, StageProp},
    time::MonoMs,
};

/// 完整小木门离场演出时长（毫秒，落在 `1.2–1.5s` 区间内）。
pub const DEPART_TOTAL_MS: u64 = 1350;
/// 退出演出硬超时（毫秒）：即便帧步长卡顿或掉帧，按墙上单调时钟超过 2.0s 也会强制收尾退出。
pub const DEPART_HARD_TIMEOUT_MS: u64 = 2000;
/// 门框右侧内沿在猫 192×192 局部画布中的 X 坐标（猫身超过此线即被门框裁切）。
pub const DOOR_CLIP_X: f32 = 166.0;
/// 判定猫已完全钻入门内的骨盆局部 X 阈值（含完整尾巴均越过门框）。
pub const DOOR_CAT_HIDDEN_PELVIS_X: f32 = 212.0;

const DOOR_POP_IN_MS: u64 = 200;
const DOOR_OPEN_END_MS: u64 = 380;
const CAT_ENTER_END_MS: u64 = 980;
const DOOR_CLOSE_END_MS: u64 = 1140;
/// 单拍步进上限，防止单帧尖刺直接跳过整段门动画（硬超时仍由 `now - started_at` 兜底）。
const MAX_DEPART_DT_MS: u64 = 250;

/// 正在播放中的退出离场演出状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepartState {
    started_at: MonoMs,
    elapsed_ms: u64,
    reason: String,
    facing_left: bool,
}

impl DepartState {
    /// 启动一次小木门离场演出。
    pub fn new(started_at: MonoMs, reason: String, facing_left: bool) -> Self {
        Self {
            started_at,
            elapsed_ms: 0,
            reason,
            facing_left,
        }
    }

    /// 构造指定毫秒进度的快照（供命令行 `voocat render --pose depart` 预览条带使用）。
    pub fn at_ms(elapsed_ms: u64, facing_left: bool) -> Self {
        Self {
            started_at: MonoMs(0),
            elapsed_ms: elapsed_ms.min(DEPART_TOTAL_MS),
            reason: String::new(),
            facing_left,
        }
    }

    /// 触发本次退出的原因文本。
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// 已推进的演出毫秒数。
    pub const fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    /// 演出期间锁定的朝向（与触发退出瞬间一致，避免突兀 180° 翻转）。
    pub const fn facing_left(&self) -> bool {
        self.facing_left
    }

    /// 推进一拍演出；达到 `1.35s` 正常结束或超过 `2.0s` 硬超时时返回 `true`。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64) -> bool {
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms.min(MAX_DEPART_DT_MS));
        self.elapsed_ms >= DEPART_TOTAL_MS
            || now.0.saturating_sub(self.started_at.0) >= DEPART_HARD_TIMEOUT_MS
    }

    /// 计算此刻小木门舞台道具的生命周期阶段（`Active(open)` 中 `open ∈ [0, 1]` 表示门扇开合度）。
    pub fn stage_prop(&self) -> StageProp {
        let e = self.elapsed_ms;
        let phase = if e < DOOR_POP_IN_MS {
            PropPhase::Entering(e as f32 / DOOR_POP_IN_MS as f32)
        } else if e < DOOR_OPEN_END_MS {
            let u = (e - DOOR_POP_IN_MS) as f32 / (DOOR_OPEN_END_MS - DOOR_POP_IN_MS) as f32;
            PropPhase::Active(smoothstep(u))
        } else if e < CAT_ENTER_END_MS {
            PropPhase::Active(1.0)
        } else if e < DOOR_CLOSE_END_MS {
            let u = (e - CAT_ENTER_END_MS) as f32 / (DOOR_CLOSE_END_MS - CAT_ENTER_END_MS) as f32;
            PropPhase::Active(1.0 - smoothstep(u))
        } else {
            let u = (e - DOOR_CLOSE_END_MS) as f32 / (DEPART_TOTAL_MS - DOOR_CLOSE_END_MS) as f32;
            PropPhase::Exiting(u.clamp(0.0, 1.0))
        };
        StageProp {
            kind: PropKind::Door,
            phase,
        }
    }

    /// 生成此刻猫咪的离场姿态：门弹出时轻巧后退半步，随后小步快走钻入门内。
    pub fn pose(&self, base: &Pose) -> Pose {
        let mut pose = *base;
        pose.mode = BodyMode::Stand;
        pose.flip = self.facing_left;
        pose.emotion = Emotion::Happy;
        pose.eye_open = 1.0;
        pose.gaze_x = 0.45;
        pose.gaze_y = 0.0;
        pose.cover_eyes = 0.0;
        pose.cover_peek = 0.0;
        pose.face_groom = 0.0;
        pose.hind_antenna = 0.0;
        pose.mouth_open = 0.0;
        pose.fur_puff = 0.0;
        pose.panic_run = 0.0;
        pose.dizzy = 0.0;
        pose.dizzy_phase = 0.0;
        pose.paw_lift = [0.0; 2];

        let e = self.elapsed_ms;
        if e < DOOR_OPEN_END_MS {
            let back = smoothstep((e as f32 / 260.0).clamp(0.0, 1.0));
            let hop = (back * std::f32::consts::PI).sin();
            pose.body_dx = -30.0 * back;
            pose.body_dy = -4.0 * hop;
            pose.body_tilt = -3.0 * hop;
            pose.head_tilt = 5.0 * back;
            pose.ear_l = 8.0 * hop;
            pose.ear_r = 8.0 * hop;
            pose.tail_lift = 14.0 + 6.0 * back;
            pose.tail_wag = (e as f32 * 0.012).sin() * 12.0;
            pose.leg_dx = [-4.0 * hop, 4.0 * hop, 3.0 * hop, -3.0 * hop];
            pose.leg_lift = [3.0 * hop, 0.0, 0.0, 2.5 * hop];
        } else if e < CAT_ENTER_END_MS {
            let u = (e - DOOR_OPEN_END_MS) as f32 / (CAT_ENTER_END_MS - DOOR_OPEN_END_MS) as f32;
            let walk_u = smoothstep(u);
            let cycle = u * 3.1 * TAU;
            let stride = 8.5;
            let s = cycle.sin();
            // 钻门时微微低头收耳、压低一点重心，整只猫从门楣下方轻巧穿过。
            let duck = smoothstep((u / 0.35).clamp(0.0, 1.0));
            pose.body_dx = -30.0 + walk_u * 186.0;
            pose.body_dy = 4.5 * duck - s.abs() * 2.8;
            pose.body_squash = 1.0 - 0.10 * duck;
            pose.spine_arch = 0.16 * duck;
            pose.body_tilt = 5.0 * duck;
            pose.head_dy = 9.0 * duck - s.abs() * 1.2;
            pose.head_tilt = 3.0 * s;
            pose.ear_l = -14.0 * duck;
            pose.ear_r = -14.0 * duck;
            pose.leg_dx = [stride * s, -stride * s, -stride * s, stride * s];
            pose.leg_lift = [
                s.max(0.0) * 5.0,
                (-s).max(0.0) * 5.0,
                (-s).max(0.0) * 4.5,
                s.max(0.0) * 4.5,
            ];
            pose.tail_lift = 16.0 - 4.0 * duck;
            pose.tail_wag = (cycle * 0.5).sin() * 14.0;
        } else {
            // 猫已完全进入门内（骨盆 X > DOOR_CAT_HIDDEN_PELVIS_X），渲染层跳过绘制猫体。
            pose.body_dx = 172.0;
            pose.tail_lift = 12.0;
        }
        pose
    }
}

fn smoothstep(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depart_completes_around_1350ms_and_cycles_door_phases() {
        let mut d = DepartState::new(MonoMs(1000), "menu".into(), false);
        assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

        assert!(!d.tick(MonoMs(1100), 100));
        assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

        assert!(!d.tick(MonoMs(1300), 200)); // 300ms: swinging open
        assert!(matches!(d.stage_prop().phase, PropPhase::Active(o) if o > 0.2 && o < 1.0));

        assert!(!d.tick(MonoMs(1550), 250)); // 550ms: wide open, cat walking in
        assert_eq!(d.stage_prop().phase, PropPhase::Active(1.0));

        assert!(!d.tick(MonoMs(2050), 250)); // 800ms
        assert!(!d.tick(MonoMs(2280), 230)); // 1030ms: closing
        assert!(matches!(d.stage_prop().phase, PropPhase::Active(o) if o < 1.0));

        assert!(!d.tick(MonoMs(2480), 200)); // 1230ms: exiting
        assert!(matches!(d.stage_prop().phase, PropPhase::Exiting(_)));

        assert!(d.tick(MonoMs(2650), 200)); // 1430ms >= 1350ms -> done
    }

    #[test]
    fn depart_enforces_2s_hard_timeout_on_stall() {
        let mut d = DepartState::new(MonoMs(500), "tray".into(), true);
        // 即使单拍 dt_ms 很小（如主循环卡顿后仅送入一小步），墙上单调时钟到 2.0s 立刻结束。
        assert!(!d.tick(MonoMs(2499), 16));
        assert!(d.tick(MonoMs(2500), 16));
    }

    #[test]
    fn depart_hides_cat_once_door_starts_closing() {
        let d = DepartState::at_ms(1020, false);
        let rig = crate::rig::RigPose::from_pose(&d.pose(&Pose::default()));
        assert!(rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X);
    }
}

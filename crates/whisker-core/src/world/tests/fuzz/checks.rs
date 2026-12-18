//! 种子化 Fuzz 测试的随机源、窗口生成与姿态/落地不变量断言辅助。

use super::super::{terrain_jump::make_win, *};
use crate::{
    geom::{floor_y, safe_scale},
    pose::Pose,
    terrain::{SurfaceId, win_to_foot},
};

pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn next(&mut self) -> u64 {
        crate::xorshift64(&mut self.0)
    }

    pub(super) fn usize(&mut self, bound: usize) -> usize {
        (self.next() as usize) % bound.max(1)
    }

    pub(super) fn i32_range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (i64::from(hi) - i64::from(lo) + 1).max(1) as u64;
        (i64::from(lo) + (self.next() % span) as i64) as i32
    }
}

pub(super) fn assert_pose_finite(pose: &Pose, seed: u64, step: usize) {
    let scalars = [
        pose.body_dx,
        pose.body_dy,
        pose.body_squash,
        pose.head_dx,
        pose.head_dy,
        pose.head_tilt,
        pose.ear_l,
        pose.ear_r,
        pose.eye_open,
        pose.eye_l,
        pose.eye_r,
        pose.gaze_x,
        pose.gaze_y,
        pose.blush,
        pose.tail_lift,
        pose.tail_wag,
        pose.cover_eyes,
        pose.cover_peek,
        pose.hind_antenna,
        pose.head_dip,
        pose.tongue_out,
        pose.mouth_open,
        pose.lick_phase,
        pose.paw_spread,
        pose.pupil_scale,
        pose.fur_puff,
        pose.spine_arch,
        pose.body_tilt,
        pose.dangle,
        pose.ground_alpha,
        pose.landing_dust,
        pose.panic_run,
        pose.dizzy,
        pose.dizzy_phase,
    ];
    for (idx, val) in scalars.iter().enumerate() {
        assert!(
            val.is_finite(),
            "seed={seed:#x} step={step} scalar[{idx}]={val}"
        );
    }
    for val in pose
        .leg_dx
        .iter()
        .chain(pose.leg_lift.iter())
        .chain(pose.paw_lift.iter())
    {
        assert!(val.is_finite(), "seed={seed:#x} step={step} limb={val}");
    }
}

pub(super) fn assert_grounded(w: &World, seed: u64, step: usize, last_event: &str) {
    if w.is_onboarding()
        || w.behavior().is_physical()
        || w.behavior.is_pounce_in_flight()
        || w.support_lost()
    {
        return;
    }
    let rect = w.rect();
    let s = safe_scale(w.scale);
    let foot = win_to_foot(w.pos, &rect, s);
    let wf_y = floor_y(&w.area(), &rect);
    let on_floor = (w.pos.y - wf_y).abs() <= 1;
    let on_window = matches!(w.support(), Some(SurfaceId::WindowTop { .. }))
        && w.support().is_some_and(|sid| {
            w.terrain()
                .platforms()
                .iter()
                .any(|p| p.id == sid && (p.y - foot.y).abs() <= 2)
                || w.support_rect.is_some_and(|r| (r.y - foot.y).abs() <= 2)
        });
    assert!(
        on_floor || on_window,
        "seed={seed:#x} step={step} ({last_event}) 疑似滞空：behavior={:?} pos={:?} foot={:?} wf_y={wf_y} support={:?} support_rect={:?}",
        w.behavior(),
        w.pos,
        foot,
        w.support(),
        w.support_rect
    );
}

pub(super) fn random_windows(
    rng: &mut Rng,
    area: Rect,
    count: usize,
) -> Vec<crate::perceive::WindowInfo> {
    (0..count)
        .map(|i| {
            let id = (i as u64 % 16) + 1;
            let width = rng.i32_range(120, 700);
            let height = rng.i32_range(80, 520);
            let x = rng.i32_range(area.x - 100, area.right() - 60);
            let y = rng.i32_range(area.y + 80, area.bottom() - 40);
            let mut win = make_win(id, (id as u32) * 10, Rect::new(x, y, width, height));
            win.minimized = rng.usize(12) == 0;
            win
        })
        .collect()
}

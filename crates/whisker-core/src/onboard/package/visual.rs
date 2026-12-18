//! 第一幕快递包裹道具的逐帧渲染参数计算（下落、轻晃、弹盖与自掀盖）。

use super::{
    PKG_CLICK_OPEN_MS, PKG_DROP_MS, PKG_LAND_MS, PKG_SELF_OPEN_MS, PKG_SHAKE_BURST_MS,
    PKG_SHAKE_PERIOD_MS, PackagePhase, PackageState, PackageVisual,
};

impl PackageState {
    /// 计算第一幕包裹道具渲染参数与猫体可见性。
    pub fn visual(&self, note: Option<String>) -> (bool, Option<PackageVisual>) {
        let (w_bulge, w_tilt, w_dust) = self.note_wiggle_offset();
        match self.phase {
            PackagePhase::Dropping { elapsed_ms } => {
                let (lift, squash, dust) = if elapsed_ms < PKG_DROP_MS {
                    let t = elapsed_ms as f32 / PKG_DROP_MS as f32;
                    (1.0 - t * t, 1.0 + 0.08 * t, 0.0)
                } else {
                    let t = (elapsed_ms - PKG_DROP_MS) as f32 / (PKG_LAND_MS - PKG_DROP_MS) as f32;
                    let s = 1.0 - 0.30 * (t * std::f32::consts::PI).sin();
                    let d = (t * std::f32::consts::PI).sin();
                    (0.0, s, d.max(w_dust))
                };
                (
                    false,
                    Some(PackageVisual {
                        lift,
                        squash: squash + w_bulge,
                        tilt: w_tilt,
                        open: 0.0,
                        dust,
                        offset_x: 0.0,
                        show_label: true,
                        note,
                        in_front_of_cat: true,
                    }),
                )
            }
            PackagePhase::WaitingClick { wait_ms } => {
                // 每 1.8 秒轻轻连晃两下（带微鼓胀与轻尘，露出洞口的尾尖随盒子一同晃动），持续等待点击。
                let phase_ms = wait_ms % PKG_SHAKE_PERIOD_MS;
                let (squash, tilt, dust) = if phase_ms < PKG_SHAKE_BURST_MS {
                    let u = phase_ms as f32 / PKG_SHAKE_BURST_MS as f32;
                    let env = (u * std::f32::consts::PI).sin();
                    let tilt = (u * 4.0 * std::f32::consts::PI).sin() * 8.5 * env;
                    let bulge = 1.0 + 0.055 * (u * 4.0 * std::f32::consts::PI).sin().abs() * env;
                    (bulge, tilt, 0.16 * env)
                } else {
                    (1.0, 0.0, 0.0)
                };
                (
                    false,
                    Some(PackageVisual {
                        lift: 0.0,
                        squash: squash + w_bulge,
                        tilt: tilt + w_tilt,
                        open: 0.0,
                        dust: dust.max(w_dust),
                        offset_x: 0.0,
                        show_label: true,
                        note,
                        in_front_of_cat: true,
                    }),
                )
            }
            PackagePhase::Opening {
                elapsed_ms,
                self_opened,
            } => {
                let dur = if self_opened {
                    PKG_SELF_OPEN_MS
                } else {
                    PKG_CLICK_OPEN_MS
                };
                let t = (elapsed_ms as f32 / dur as f32).clamp(0.0, 1.0);
                let (squash, tilt, open, dust) = if self_opened {
                    // 超时自掀盖：前 32% 从盒内顶起盖子并剧烈一晃，随后掀翻盒盖窜出。
                    if t < 0.32 {
                        let u = t / 0.32;
                        let nudge = (u * std::f32::consts::PI).sin();
                        (
                            1.0 + 0.11 * nudge,
                            (u * 2.0 * std::f32::consts::PI).sin() * 9.0,
                            0.22 * u,
                            0.25 * nudge,
                        )
                    } else {
                        let u = (t - 0.32) / 0.68;
                        let open = (0.22 + 0.78 * (u / 0.55).min(1.0)).clamp(0.0, 1.0);
                        let recoil = 1.0 - 0.14 * ((u * 2.0).min(1.0) * std::f32::consts::PI).sin();
                        (recoil, 0.0, open, (1.0 - u).clamp(0.0, 1.0) * 0.9)
                    }
                } else {
                    // 点击瞬间盒盖立刻弹开、丝带甩飞。
                    let open = (t / 0.45).clamp(0.0, 1.0);
                    let recoil = 1.0 - 0.14 * ((t * 2.0).min(1.0) * std::f32::consts::PI).sin();
                    let dust = (1.0 - t).clamp(0.0, 1.0) * 0.9;
                    (recoil, 0.0, open, dust)
                };
                let show_cat = open >= 0.35;
                (
                    show_cat,
                    Some(PackageVisual {
                        lift: 0.0,
                        squash,
                        tilt,
                        open,
                        dust,
                        offset_x: 0.0,
                        show_label: true,
                        note,
                        in_front_of_cat: !show_cat,
                    }),
                )
            }
            PackagePhase::Darting(_) => (true, None),
        }
    }
}

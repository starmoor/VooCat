//! 四肢骨骼（站/坐/卧/垂悬）的 2-Bone IK 目标点与关节位置构建。

use super::{BodyMode, GROUND, LegRig, Pose, TORSO_TILT_PIVOT, lerp2, rotate_pt, solve_2bone_ik};

pub(in crate::rig) fn build_legs(
    p: &Pose,
    squash_pt: impl Fn([f32; 2]) -> [f32; 2],
) -> [LegRig; 4] {
    let limb_scale = 1.0 + 0.40 * p.limb_stretch;
    let width_scale = 1.0 - 0.14 * p.limb_stretch;
    let spine_delta = 46.0 * 0.45 * p.spine_stretch;
    let spine_front = spine_delta * 0.44;
    let spine_back = -spine_delta * 0.56;
    let mut legs = match p.mode {
        BodyMode::Stand => {
            let xs = [111.5, 105.5, 65.5, 79.5];
            // 基准站姿腿长温和加长 ~12%，配合 2-Bone IK 呈现自然猫腿屈膝弧度。
            let hips_y = [103.5, 103.5, 105.5, 105.5];
            let arch = p.spine_arch;
            let tiptoe = ((arch - 0.45) / 0.40).clamp(0.0, 1.0)
                * ((p.fur_puff - 0.55) / 0.45).clamp(0.0, 1.0);
            std::array::from_fn(|i| {
                let is_front = i < 2;
                let dx = p.leg_dx[i];
                let lift = p.leg_lift[i];
                let inward = if is_front { -4.0 } else { 4.0 } * tiptoe;
                let spine_x = if is_front { spine_front } else { spine_back };
                let mut hip = squash_pt([
                    xs[i]
                        + spine_x
                        + inward
                        + if is_front && arch < 0.0 {
                            4.0 * (-arch)
                        } else {
                            0.0
                        },
                    hips_y[i] - 5.0 * tiptoe
                        + if is_front && arch < 0.0 {
                            10.0 * (-arch)
                        } else if !is_front && arch < 0.0 {
                            -4.0 * (-arch)
                        } else {
                            0.0
                        },
                ]);
                if p.body_tilt.abs() > 0.01 {
                    let pivot = (
                        TORSO_TILT_PIVOT.0 + p.body_dx,
                        TORSO_TILT_PIVOT.1 + p.body_dy,
                    );
                    hip = rotate_pt(hip, pivot, p.body_tilt);
                }
                let reach_x = if is_front {
                    10.5 * p.limb_stretch
                } else {
                    -11.5 * p.limb_stretch
                };
                let stretch_lift = 4.0 * p.limb_stretch;
                let paw = [
                    xs[i] + spine_x * 0.65 + reach_x + inward * 0.65 + dx + p.body_dx,
                    GROUND - 4.5 - lift - stretch_lift + p.body_dy * 0.15,
                ];
                let bend = if is_front { -1.0 } else { 1.0 };
                let bone = (21.85 + 3.8 * tiptoe) * p.body_squash.powf(0.75) * limb_scale;
                let knee = solve_2bone_ik(hip, paw, bone, bone, bend);
                LegRig {
                    hip,
                    knee,
                    paw,
                    width: (15.0 - 2.2 * tiptoe) * width_scale,
                    paw_spread: p.paw_spread,
                    pad_vis: 0.0,
                }
            })
        }
        BodyMode::Sit => {
            let ant = p.hind_antenna;
            let typing = p.prop == crate::pose::Prop::Keyboard;
            let kneading = p.prop == crate::pose::Prop::Blanket;
            let holding_tube = p.prop == crate::pose::Prop::TreatTube;
            // 前近腿：正常坐姿落胸前；敲键盘时抬到倾斜桌沿键盘键帽上；踩奶时按压爪微陷软垫并张开脚趾；
            // 吃猫条时向前上方抱住猫条前下侧；举腿舔毛时稳稳撑在身前稳住重心
            let front_near = {
                let lift = p.paw_lift[0];
                let press = if kneading {
                    (1.0 - (lift / 3.8).clamp(0.0, 1.0)).powf(1.2)
                } else {
                    0.0
                };
                let rest_hip = if holding_tube {
                    squash_pt([111.0 + spine_front * 0.6, 117.0])
                } else {
                    squash_pt([119.0 + spine_front * 0.6, 101.0])
                };
                let rest_paw = if typing {
                    [121.0 + p.body_dx + lift * 0.45, GROUND - 12.5 - lift]
                } else if kneading {
                    [
                        120.0 + p.body_dx + lift * 0.35 + press * 1.2,
                        GROUND - 6.8 - lift + press * 2.6,
                    ]
                } else if holding_tube {
                    [157.0 + p.body_dx - lift * 0.35, 96.5 + lift * 0.25]
                } else {
                    [
                        119.0 + p.body_dx + lift * 0.8 + 6.0 * p.limb_stretch,
                        GROUND - 4.5 - lift,
                    ]
                };
                let sit_bone = if holding_tube {
                    24.5 * limb_scale
                } else {
                    25.5 * limb_scale
                };
                let bend = if holding_tube { 1.0 } else { -1.0 };
                let rest_knee = solve_2bone_ik(rest_hip, rest_paw, sit_bone, sit_bone, bend);

                let ant_hip = squash_pt([112.0, 108.0]);
                let ant_knee = squash_pt([104.0, 128.0]);
                let ant_paw = [98.0 + p.body_dx, GROUND - 4.5 - lift];
                let spread = if kneading {
                    0.20 + 0.62 * press
                } else if holding_tube {
                    (0.32 + 0.04 * lift).clamp(0.0, 0.55)
                } else {
                    p.paw_spread * (1.0 - 0.6 * ant)
                };
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: if holding_tube { 12.8 } else { 14.5 - 1.0 * ant },
                    paw_spread: spread,
                    pad_vis: 0.0,
                }
            };
            // 前远腿：敲键盘时落在更远一侧键区以契合透视倾角；踩奶时与前近腿交替按压微张；
            // 吃猫条时从右侧探出、白爪尖搭在猫条上沿，与前近爪一上一下双爪合抱猫条；举腿舔毛时向外撑地，形成稳固三脚支撑
            let front_far = {
                let lift = p.paw_lift[1];
                let press = if kneading {
                    (1.0 - (lift / 3.8).clamp(0.0, 1.0)).powf(1.2)
                } else {
                    0.0
                };
                let rest_hip = if holding_tube {
                    squash_pt([134.0 + spine_front * 0.6, 113.0])
                } else {
                    squash_pt([137.0 + spine_front * 0.6, 101.0])
                };
                let rest_paw = if typing {
                    [145.0 + p.body_dx + lift * 0.45, GROUND - 16.0 - lift]
                } else if kneading {
                    [
                        139.0 + p.body_dx + lift * 0.35 + press * 1.2,
                        GROUND - 8.2 - lift + press * 2.6,
                    ]
                } else if holding_tube {
                    [181.0 + p.body_dx - lift * 0.35, 72.0 + lift * 0.25]
                } else {
                    [
                        137.0 + p.body_dx + lift * 0.8 + 6.0 * p.limb_stretch,
                        GROUND - 4.5 - lift,
                    ]
                };
                let sit_bone = if holding_tube {
                    29.5 * limb_scale
                } else {
                    25.5 * limb_scale
                };
                let bend = if holding_tube { 1.0 } else { -1.0 };
                let rest_knee = solve_2bone_ik(rest_hip, rest_paw, sit_bone, sit_bone, bend);

                let ant_hip = squash_pt([140.0, 108.0]);
                let ant_knee = squash_pt([149.0, 127.0]);
                let ant_paw = [156.0 + p.body_dx, GROUND - 4.5 - lift];
                let spread = if kneading {
                    0.20 + 0.62 * press
                } else if holding_tube {
                    (0.32 + 0.04 * lift).clamp(0.0, 0.55)
                } else {
                    p.paw_spread * (1.0 - 0.6 * ant)
                };
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: if holding_tube { 12.5 } else { 14.5 - 1.0 * ant },
                    paw_spread: spread,
                    pad_vis: 0.0,
                }
            };
            // 近侧后腿：正常坐姿收在臀侧；hind_antenna > 0 时大腿粗壮蓬松、小腿微弯收细直竖成天线！
            let back_near = {
                let rest_hip = squash_pt([86.0, 134.0]);
                let rest_knee = squash_pt([98.0, 142.0]);
                let rest_paw = [104.0 + p.body_dx, GROUND - 4.5];

                let brush = p.tongue_out * p.lick_phase.sin() * ant;
                let ant_hip = squash_pt([74.0, 132.0]);
                let ant_knee = squash_pt([66.0 - brush * 2.2, 82.0 - brush * 1.0]);
                let ant_paw = [62.0 - brush * 3.4 + p.body_dx, 26.0 + p.body_dy * 0.4];

                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: 14.5,
                    paw_spread: (p.paw_spread + ant * 0.85).clamp(0.0, 1.0),
                    pad_vis: ant,
                }
            };
            // 远侧后腿：举腿舔毛时自然前伸平放在身前地面，露出放松的后爪肉垫
            let back_far = {
                let rest_hip = squash_pt([92.0, 136.0]);
                let rest_knee = squash_pt([102.0, 142.5]);
                let rest_paw = [108.0 + p.body_dx, GROUND - 4.5];

                let ant_hip = squash_pt([94.0, 136.0]);
                let ant_knee = squash_pt([112.0, 143.0]);
                let ant_paw = [132.0 + p.body_dx, GROUND - 4.5];
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: 14.0,
                    paw_spread: 0.35 * ant,
                    pad_vis: 0.85 * ant,
                }
            };
            [front_near, front_far, back_near, back_far]
        }
        BodyMode::Lie => {
            // 卧姿同样响应微小的 leg_dx/leg_lift 偏移（如 DreamKick 梦中抽爪）。
            let specs = [
                ([118.0, 134.0], [122.0, 141.5], 123.5, 15.0),
                ([132.0, 134.0], [136.0, 141.5], 137.5, 15.0),
                ([58.0, 136.0], [66.0, 142.5], 72.0, 15.0),
                ([66.0, 136.0], [74.0, 142.5], 80.0, 14.0),
            ];
            std::array::from_fn(|i| {
                let (hip, knee, paw_x, width) = specs[i];
                let dx = p.leg_dx[i];
                let lift = p.leg_lift[i];
                LegRig {
                    hip: squash_pt(hip),
                    knee: squash_pt([knee[0] + dx * 0.5, knee[1] - lift * 0.5]),
                    paw: [paw_x + p.body_dx + dx, GROUND - 4.5 - lift],
                    width,
                    paw_spread: 0.0,
                    pad_vis: 0.0,
                }
            })
        }
    };

    // 被拎起悬空时：四肢自然受重力垂下并轻微张开，交给物理混合器做布娃娃摆荡
    if p.dangle > 0.0 {
        let d = p.dangle;
        let dangle_specs = [
            ([108.0, 102.0], [116.0, 147.0], -1.0),
            ([122.0, 102.0], [131.0, 145.0], -1.0),
            ([76.0, 122.0], [72.0, 168.0], 1.0),
            ([90.0, 122.0], [92.0, 166.0], 1.0),
        ];
        for (i, (dh, dp, bend)) in dangle_specs.into_iter().enumerate() {
            let dk = solve_2bone_ik(dh, dp, 24.0, 24.0, bend);
            legs[i].hip = lerp2(legs[i].hip, dh, d);
            legs[i].knee = lerp2(legs[i].knee, dk, d);
            legs[i].paw = lerp2(legs[i].paw, dp, d);
            legs[i].paw_spread = legs[i].paw_spread.max(0.5 * d);
        }
    }

    legs
}

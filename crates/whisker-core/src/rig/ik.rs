//! 2D 骨骼的 2-Bone 解析逆运动学（IK）、四肢与尾巴构建及几何插值辅助函数。

use super::*;

/// 2-Bone 解析逆运动学（IK）：给定髋/肩关节 `hip`、目标落脚点 `paw`、
/// 上下段骨长 `l1`/`l2` 以及弯曲方向 `bend_sign`（前肘向后 `-1.0`，后膝向前 `+1.0`），
/// 精确求解自然弯曲的膝/肘关节位置。
pub(super) fn solve_2bone_ik(
    hip: [f32; 2],
    paw: [f32; 2],
    l1: f32,
    l2: f32,
    bend_sign: f32,
) -> [f32; 2] {
    if !l1.is_finite() || !l2.is_finite() || l1 <= 0.0 || l2 <= 0.0 {
        return hip;
    }
    let dx = paw[0] - hip[0];
    let dy = paw[1] - hip[1];
    let dist = dx.hypot(dy);
    if !dist.is_finite() {
        return hip;
    }
    let dist = dist.max(1e-3);
    let max_reach = (l1 + l2) * 0.995;
    let min_reach = (l1 - l2).abs().max(2.0).min(max_reach);
    let clamped = dist.clamp(min_reach, max_reach);

    let cos_a = ((l1 * l1 + clamped * clamped - l2 * l2) / (2.0 * l1 * clamped)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

    let ux = dx / dist;
    let uy = dy / dist;
    // 垂直于 hip->paw 的法向量（y 轴向下，(-uy, ux) 指向屏幕右侧/前方）
    let px = -uy * bend_sign;
    let py = ux * bend_sign;

    [
        hip[0] + (ux * cos_a + px * sin_a) * l1,
        hip[1] + (uy * cos_a + py * sin_a) * l1,
    ]
}

pub(super) fn build_legs(p: &Pose, squash_pt: impl Fn([f32; 2]) -> [f32; 2]) -> [LegRig; 4] {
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
            // 前近腿：正常坐姿落胸前；敲键盘时抬到倾斜桌沿键盘键帽上；踩奶时按压爪微陷软垫并张开脚趾；举腿舔毛时稳稳撑在身前稳住重心
            let front_near = {
                let lift = p.paw_lift[0];
                let press = if kneading {
                    (1.0 - (lift / 3.8).clamp(0.0, 1.0)).powf(1.2)
                } else {
                    0.0
                };
                let rest_hip = squash_pt([119.0 + spine_front * 0.6, 101.0]);
                let rest_paw = if typing {
                    [121.0 + p.body_dx + lift * 0.45, GROUND - 12.5 - lift]
                } else if kneading {
                    [
                        120.0 + p.body_dx + lift * 0.35 + press * 1.2,
                        GROUND - 6.8 - lift + press * 2.6,
                    ]
                } else {
                    [
                        119.0 + p.body_dx + lift * 0.8 + 6.0 * p.limb_stretch,
                        GROUND - 4.5 - lift,
                    ]
                };
                let sit_bone = 25.5 * limb_scale;
                let rest_knee = solve_2bone_ik(rest_hip, rest_paw, sit_bone, sit_bone, -1.0);

                let ant_hip = squash_pt([112.0, 108.0]);
                let ant_knee = squash_pt([104.0, 128.0]);
                let ant_paw = [98.0 + p.body_dx, GROUND - 4.5 - lift];
                let spread = if kneading {
                    0.20 + 0.62 * press
                } else {
                    p.paw_spread * (1.0 - 0.6 * ant)
                };
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: 14.5 - 1.0 * ant,
                    paw_spread: spread,
                    pad_vis: 0.0,
                }
            };
            // 前远腿：敲键盘时落在更远一侧键区以契合透视倾角；踩奶时与前近腿交替按压微张；举腿舔毛时向外撑地，形成稳固三脚支撑
            let front_far = {
                let lift = p.paw_lift[1];
                let press = if kneading {
                    (1.0 - (lift / 3.8).clamp(0.0, 1.0)).powf(1.2)
                } else {
                    0.0
                };
                let rest_hip = squash_pt([137.0 + spine_front * 0.6, 101.0]);
                let rest_paw = if typing {
                    [145.0 + p.body_dx + lift * 0.45, GROUND - 16.0 - lift]
                } else if kneading {
                    [
                        139.0 + p.body_dx + lift * 0.35 + press * 1.2,
                        GROUND - 8.2 - lift + press * 2.6,
                    ]
                } else {
                    [
                        137.0 + p.body_dx + lift * 0.8 + 6.0 * p.limb_stretch,
                        GROUND - 4.5 - lift,
                    ]
                };
                let sit_bone = 25.5 * limb_scale;
                let rest_knee = solve_2bone_ik(rest_hip, rest_paw, sit_bone, sit_bone, -1.0);

                let ant_hip = squash_pt([140.0, 108.0]);
                let ant_knee = squash_pt([149.0, 127.0]);
                let ant_paw = [156.0 + p.body_dx, GROUND - 4.5 - lift];
                let spread = if kneading {
                    0.20 + 0.62 * press
                } else {
                    p.paw_spread * (1.0 - 0.6 * ant)
                };
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: 14.5 - 1.0 * ant,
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

pub(super) fn build_tail(p: &Pose, squash_pt: impl Fn([f32; 2]) -> [f32; 2]) -> [[f32; 2]; 4] {
    let wag = p.tail_wag.to_radians().sin();
    let spine_back = -46.0 * 0.45 * p.spine_stretch * 0.56;
    let (root, c1, c2, tip) = match p.mode {
        BodyMode::Stand => (
            [54.0 + spine_back, 105.5],
            [28.0 + spine_back, 107.5],
            [12.0 + spine_back, 83.5 - wag * 4.5],
            [28.0 + spine_back, 57.5 - wag * 7.5],
        ),
        BodyMode::Sit => {
            let ant = p.hind_antenna;
            let rest = (
                [78.0 + spine_back * 0.6, 136.0],
                [42.0 + spine_back * 0.6, 144.0 + wag],
                [148.0 + wag * 3.0, 147.0],
                [168.0 + wag * 4.0, 138.0],
            );
            let groom = (
                [72.0 + spine_back * 0.6, 138.0],
                [48.0 + spine_back * 0.6, 144.0 + wag],
                [26.0 + spine_back * 0.6, 145.5 + wag],
                [10.0, 140.0 + wag * 2.0],
            );
            (
                lerp2(rest.0, groom.0, ant),
                lerp2(rest.1, groom.1, ant),
                lerp2(rest.2, groom.2, ant),
                lerp2(rest.3, groom.3, ant),
            )
        }
        BodyMode::Lie => (
            [50.0 + spine_back * 0.6, 130.0],
            [20.0 + spine_back * 0.6, 138.0],
            [70.0, 143.0 + wag],
            [130.0, 145.0 + wag * 2.0],
        ),
    };
    let raw_root = root;
    let mut root = squash_pt(raw_root);
    let tail_dx = root[0] - raw_root[0];
    let place = |pt: [f32; 2]| {
        rotate_pt(
            [pt[0] + tail_dx, squash_pt(pt)[1]],
            (root[0], root[1]),
            p.tail_lift,
        )
    };
    let mut c1 = place(c1);
    let mut c2 = place(c2);
    let mut tip = place(tip);

    // 高拉长「窜（Dart）」区间：尾巴水平拉直拖在身后（钳制左边界防止出画布）。
    let dart = dart_intensity_of(p.spine_stretch, p.limb_stretch);
    if dart > 0.01 && p.dangle <= 0.15 {
        c1 = lerp2(c1, [(root[0] - 15.0).max(16.0), root[1] - 1.5], dart);
        c2 = lerp2(
            c2,
            [(root[0] - 29.0).max(11.0), root[1] - 2.5 + wag * 1.5],
            dart,
        );
        tip = lerp2(
            tip,
            [(root[0] - 41.0).max(8.0), root[1] - 1.0 + wag * 2.5],
            dart,
        );
    }

    // 被拎起悬空时尾巴放松下垂
    if p.dangle > 0.0 {
        let d = p.dangle;
        root = lerp2(root, [64.0, 126.0], d);
        c1 = lerp2(c1, [48.0, 144.0], d);
        c2 = lerp2(c2, [42.0, 162.0], d);
        tip = lerp2(tip, [52.0, 174.0], d);
    }

    [root, c1, c2, tip]
}

pub(super) fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub(super) fn rotate_pt(pt: [f32; 2], pivot: (f32, f32), degrees: f32) -> [f32; 2] {
    let rad = degrees.to_radians();
    let (s, c) = rad.sin_cos();
    let dx = pt[0] - pivot.0;
    let dy = pt[1] - pivot.1;
    [pivot.0 + dx * c - dy * s, pivot.1 + dx * s + dy * c]
}

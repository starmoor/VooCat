//! 2D 主动布娃娃骨骼系统（Active Ragdoll）与惯性融合混合器，含 2-Bone IK 四肢与弹簧过渡。
//! - 统一站、坐、趴、伸懒腰、扑、竖腿舔毛与悬空拖拽到同一套 2D 骨骼关节空间；
//! - 四肢采用 2-Bone 解析逆运动学（IK）自动求解膝/肘弯曲，告别僵硬直棍腿；
//! - 动作中途切换时保留全部关节位置与速度（Inertialization），绝不突兀回弹；
//! - 支持可变刚度（布娃娃垂腿/睡眠松弛）、窗口加减速惯性拖尾、落地/摸头冲量与连续转身。

use crate::pose::{
    BodyMode, Collar, Emotion, HEAD_CENTER, HEAD_CENTER_LIE, HEAD_CENTER_SIT, Pose, Prop,
};

/// 画布边长与脚底线，与 `whisker_render::cat` 一致。
const CANVAS: f32 = 192.0;
const GROUND: f32 = 150.0;
const BODY_PIVOT: (f32, f32) = (88.0, 150.0);
const NECK_PIVOT: (f32, f32) = (118.0, 92.0);
const TORSO_TILT_PIVOT: (f32, f32) = (92.0, 112.0);

/// 两条关节骨骼的腿：大腿根 -> 膝/肘 -> 爪尖。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegRig {
    pub hip: [f32; 2],
    pub knee: [f32; 2],
    pub paw: [f32; 2],
    pub width: f32,
    pub paw_spread: f32,
    pub pad_vis: f32,
}

/// 统一 2D 猫骨骼姿态（右向局部坐标系，192×192 画布）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigPose {
    // 脊椎与躯干包络
    pub pelvis: [f32; 2],
    pub chest: [f32; 2],
    pub neck: [f32; 2],
    pub head: [f32; 2],
    pub head_tilt: f32,
    pub body_squash: f32,
    pub torso_belly_drop: f32,
    pub torso_back_arch: f32,
    pub sit_blend: f32,
    pub lie_blend: f32,
    pub dangle: f32,

    // 四条两段式关节腿：[前近, 前远, 后近, 后远]
    pub legs: [LegRig; 4],

    // 四节点尾巴链：根 -> 中1 -> 中2 -> 尖
    pub tail: [[f32; 2]; 4],

    // 头部与表情细节
    pub ear_l: f32,
    pub ear_r: f32,
    pub eye_open: f32,
    pub eye_l: f32,
    pub eye_r: f32,
    pub gaze_x: f32,
    pub gaze_y: f32,
    pub blush: f32,
    pub pupil_scale: f32,
    pub tongue_out: f32,
    pub lick_phase: f32,
    pub fur_puff: f32,
    pub cover_eyes: f32,
    pub cover_peek: f32,
    pub hind_antenna: f32,

    pub ground_alpha: f32,
    pub landing_dust: f32,
    pub panic_run: f32,

    // 连续朝向缩放（+1.0 朝右，-1.0 朝左；转身时弹性过渡，不变成纸片）
    pub facing_scale: f32,
    // 离散状态
    pub emotion: Emotion,
    pub collar: Collar,
    pub flip: bool,
    pub prop: Prop,
}

impl Default for RigPose {
    fn default() -> Self {
        Self::from_pose(&Pose::default())
    }
}

impl RigPose {
    /// 把抽象 `Pose` 解析为统一 2D 骨骼坐标。
    pub fn from_pose(raw: &Pose) -> Self {
        let p = raw.sanitized();
        // 竖腿舔毛时视线锁定在猫自身局部坐标系的大腿位置，不随朝向翻转而反向看歪。
        let (gx, gy) = if p.flip && p.hind_antenna <= 0.15 {
            (-p.gaze_x, p.gaze_y)
        } else {
            (p.gaze_x, p.gaze_y)
        };

        let (
            mut pelvis,
            mut chest,
            mut neck,
            mut head,
            mut belly_drop,
            mut back_arch,
            sit_b,
            lie_b,
        ) = match p.mode {
            BodyMode::Stand => (
                [64.0, 108.0],
                [110.0, 104.0],
                [118.0, 92.0],
                [HEAD_CENTER.0, HEAD_CENTER.1],
                134.0,
                77.0,
                0.0,
                0.0,
            ),
            BodyMode::Sit => (
                [94.0, 134.0],
                [122.0, 102.0],
                [118.0, 81.0],
                [HEAD_CENTER_SIT.0, HEAD_CENTER_SIT.1],
                150.0,
                76.0,
                1.0,
                0.0,
            ),
            BodyMode::Lie => (
                [64.0, 134.0],
                [126.0, 122.0],
                [131.0, 106.0],
                [HEAD_CENTER_LIE.0, HEAD_CENTER_LIE.1],
                150.0,
                99.0,
                0.0,
                1.0,
            ),
        };

        // 脊柱弓背（>0）与塌腰压低前胸（<0，用于伸懒腰/蓄力扑）
        let arch = p.spine_arch;
        if arch < 0.0 {
            let a = -arch;
            chest[1] += 13.0 * a;
            chest[0] += 5.0 * a;
            neck[1] += 11.0 * a;
            head[1] += 10.0 * a;
            pelvis[1] -= 5.0 * a;
            back_arch += 5.0 * a;
            belly_drop += 5.0 * a;
        } else if arch > 0.0 {
            back_arch -= 16.0 * arch;
            belly_drop -= 7.0 * arch;
            pelvis[0] += 5.0 * arch;
            chest[0] -= 4.0 * arch;
            pelvis[1] -= 4.0 * arch;
            chest[1] -= 3.0 * arch;
        }

        // 被拎起悬空的布娃娃垂坠：重力拉长下半身、胸颈微提
        let d = p.dangle;
        if d > 0.0 {
            pelvis[0] += 10.0 * d;
            pelvis[1] += 16.0 * d;
            chest[0] -= 4.0 * d;
            chest[1] -= 5.0 * d;
            neck[1] -= 6.0 * d;
            head[1] -= 7.0 * d;
            belly_drop += 12.0 * d;
            back_arch -= 4.0 * d;
        }

        // 舔毛低头凑近竖起的后腿大腿根部
        let dip = p.head_dip;
        let mut head_tilt = p.head_tilt + gx * 5.0;
        if dip > 0.0 {
            head[0] -= 20.0 * dip;
            head[1] += 20.0 * dip;
            neck[0] -= 10.0 * dip;
            neck[1] += 9.0 * dip;
            head_tilt -= 26.0 * dip;
        }

        // 整体身体位移与压扁
        let squash_pt = |pt: [f32; 2]| -> [f32; 2] {
            let x = BODY_PIVOT.0 + (pt[0] - BODY_PIVOT.0) / p.body_squash.sqrt() + p.body_dx;
            let y = BODY_PIVOT.1 + (pt[1] - BODY_PIVOT.1) * p.body_squash + p.body_dy;
            [x, y]
        };
        pelvis = squash_pt(pelvis);
        chest = squash_pt(chest);
        neck = [
            neck[0] + p.body_dx,
            BODY_PIVOT.1 + (neck[1] - BODY_PIVOT.1) * p.body_squash + p.body_dy * 0.75,
        ];

        // 躯干俯仰角（奔跑前倾、扑跃抬头、刹车后仰）
        let tilt = p.body_tilt;
        if tilt.abs() > 0.01 {
            let pivot = (
                TORSO_TILT_PIVOT.0 + p.body_dx,
                TORSO_TILT_PIVOT.1 + p.body_dy,
            );
            pelvis = rotate_pt(pelvis, pivot, tilt);
            chest = rotate_pt(chest, pivot, tilt);
            neck = rotate_pt(neck, pivot, tilt);
            head = rotate_pt(head, pivot, tilt * 0.65);
            head_tilt += tilt * 0.35;
        }

        // 头部在脖子之上叠加偏移与视线微动
        let (hx, hy) = p.mode.head_center();
        let neck_rot = (
            NECK_PIVOT.0 + hx - HEAD_CENTER.0 + p.body_dx,
            NECK_PIVOT.1 + hy - HEAD_CENTER.1 + p.body_dy * 0.6,
        );
        let head_base = [
            head[0] + p.body_dx + p.head_dx + gx * 1.6,
            head[1] + p.body_dy * 0.6 + p.head_dy + gy * 1.2,
        ];
        head = rotate_pt(head_base, neck_rot, head_tilt);

        // 四条腿骨骼：0=前近, 1=前远, 2=后近, 3=后远（带 2-Bone IK）
        let legs = build_legs(&p, squash_pt);

        // 尾巴四节点
        let tail = build_tail(&p, squash_pt);

        Self {
            pelvis,
            chest,
            neck,
            head,
            head_tilt,
            body_squash: p.body_squash,
            torso_belly_drop: BODY_PIVOT.1
                + (belly_drop - BODY_PIVOT.1) * p.body_squash
                + p.body_dy,
            torso_back_arch: BODY_PIVOT.1 + (back_arch - BODY_PIVOT.1) * p.body_squash + p.body_dy,
            sit_blend: sit_b * (1.0 - d),
            lie_blend: lie_b * (1.0 - d),
            dangle: d,
            legs,
            tail,
            ear_l: p.ear_l,
            ear_r: p.ear_r,
            eye_open: p.eye_open,
            eye_l: p.eye_l,
            eye_r: p.eye_r,
            gaze_x: gx,
            gaze_y: gy,
            blush: p.blush,
            pupil_scale: p.pupil_scale,
            tongue_out: p.tongue_out,
            lick_phase: p.lick_phase,
            fur_puff: p.fur_puff,
            cover_eyes: p.cover_eyes,
            cover_peek: p.cover_peek,
            hind_antenna: p.hind_antenna,
            ground_alpha: p.ground_alpha,
            landing_dust: p.landing_dust,
            panic_run: p.panic_run,
            facing_scale: if p.flip { -1.0 } else { 1.0 },
            emotion: p.emotion,
            collar: p.collar,
            flip: p.flip,
            prop: p.prop,
        }
    }

    /// 举起的近侧后腿爪尖在目标画布（如 192×288 整窗）中的实时坐标，供信号波纹对齐。
    pub fn antenna_paw_tip(&self, origin: (f32, f32)) -> (f32, f32) {
        let raw = self.legs[2].paw;
        let x = CANVAS * 0.5 + (raw[0] - CANVAS * 0.5) * self.facing_scale;
        (origin.0 + x, origin.1 + raw[1])
    }

    /// 头部中心在猫 192×192 局部画布中的坐标（已考虑朝向缩放）。
    pub fn head_in_canvas(&self) -> (f32, f32) {
        let x = CANVAS * 0.5 + (self.head[0] - CANVAS * 0.5) * self.facing_scale;
        (x, self.head[1])
    }
}

/// 2-Bone 解析逆运动学（IK）：给定髋/肩关节 `hip`、目标落脚点 `paw`、
/// 上下段骨长 `l1`/`l2` 以及弯曲方向 `bend_sign`（前肘向后 `-1.0`，后膝向前 `+1.0`），
/// 精确求解自然弯曲的膝/肘关节位置。
fn solve_2bone_ik(hip: [f32; 2], paw: [f32; 2], l1: f32, l2: f32, bend_sign: f32) -> [f32; 2] {
    let dx = paw[0] - hip[0];
    let dy = paw[1] - hip[1];
    let dist_sq = dx * dx + dy * dy;
    let dist = dist_sq.sqrt().max(1e-3);
    let max_reach = (l1 + l2) * 0.995;
    let min_reach = (l1 - l2).abs().max(2.0);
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

fn build_legs(p: &Pose, squash_pt: impl Fn([f32; 2]) -> [f32; 2]) -> [LegRig; 4] {
    let mut legs = match p.mode {
        BodyMode::Stand => {
            let xs = [111.5, 105.5, 65.5, 79.5];
            let hips_y = [108.0, 108.0, 110.0, 110.0];
            let arch = p.spine_arch;
            std::array::from_fn(|i| {
                let is_front = i < 2;
                let dx = p.leg_dx[i];
                let lift = p.leg_lift[i];
                let mut hip = squash_pt([
                    xs[i]
                        + if is_front && arch < 0.0 {
                            4.0 * (-arch)
                        } else {
                            0.0
                        },
                    hips_y[i]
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
                let paw = [
                    xs[i] + dx + p.body_dx,
                    GROUND - 4.5 - lift + p.body_dy * 0.15,
                ];
                let bend = if is_front { -1.0 } else { 1.0 };
                let bone = 19.5 * p.body_squash.powf(0.75);
                let knee = solve_2bone_ik(hip, paw, bone, bone, bend);
                LegRig {
                    hip,
                    knee,
                    paw,
                    width: 15.0,
                    paw_spread: p.paw_spread,
                    pad_vis: 0.0,
                }
            })
        }
        BodyMode::Sit => {
            let ant = p.hind_antenna;
            // 前近腿：正常坐姿落胸前；举腿舔毛时稳稳撑在身前（靠近大腿一侧）稳住重心
            let front_near = {
                let lift = p.paw_lift[0];
                let rest_hip = squash_pt([119.0, 104.0]);
                let rest_paw = [119.0 + p.body_dx + lift * 0.8, GROUND - 4.5 - lift];
                let rest_knee = solve_2bone_ik(rest_hip, rest_paw, 23.0, 23.0, -1.0);

                let ant_hip = squash_pt([112.0, 108.0]);
                let ant_knee = squash_pt([104.0, 128.0]);
                let ant_paw = [98.0 + p.body_dx, GROUND - 4.5 - lift];
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: 14.5 - 1.0 * ant,
                    paw_spread: p.paw_spread * (1.0 - 0.6 * ant),
                    pad_vis: 0.0,
                }
            };
            // 前远腿：举腿舔毛时向外撑地，形成稳固三脚支撑
            let front_far = {
                let lift = p.paw_lift[1];
                let rest_hip = squash_pt([137.0, 104.0]);
                let rest_paw = [137.0 + p.body_dx + lift * 0.8, GROUND - 4.5 - lift];
                let rest_knee = solve_2bone_ik(rest_hip, rest_paw, 23.0, 23.0, -1.0);

                let ant_hip = squash_pt([140.0, 108.0]);
                let ant_knee = squash_pt([149.0, 127.0]);
                let ant_paw = [156.0 + p.body_dx, GROUND - 4.5 - lift];
                LegRig {
                    hip: lerp2(rest_hip, ant_hip, ant),
                    knee: lerp2(rest_knee, ant_knee, ant),
                    paw: lerp2(rest_paw, ant_paw, ant),
                    width: 14.5 - 1.0 * ant,
                    paw_spread: p.paw_spread * (1.0 - 0.6 * ant),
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
            let front_near = LegRig {
                hip: squash_pt([118.0, 134.0]),
                knee: squash_pt([122.0, 141.5]),
                paw: [123.5 + p.body_dx, GROUND - 4.5],
                width: 15.0,
                paw_spread: 0.0,
                pad_vis: 0.0,
            };
            let front_far = LegRig {
                hip: squash_pt([132.0, 134.0]),
                knee: squash_pt([136.0, 141.5]),
                paw: [137.5 + p.body_dx, GROUND - 4.5],
                width: 15.0,
                paw_spread: 0.0,
                pad_vis: 0.0,
            };
            let back_near = LegRig {
                hip: squash_pt([58.0, 136.0]),
                knee: squash_pt([66.0, 142.5]),
                paw: [72.0 + p.body_dx, GROUND - 4.5],
                width: 15.0,
                paw_spread: 0.0,
                pad_vis: 0.0,
            };
            let back_far = LegRig {
                hip: squash_pt([66.0, 136.0]),
                knee: squash_pt([74.0, 142.5]),
                paw: [80.0 + p.body_dx, GROUND - 4.5],
                width: 14.0,
                paw_spread: 0.0,
                pad_vis: 0.0,
            };
            [front_near, front_far, back_near, back_far]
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

fn build_tail(p: &Pose, squash_pt: impl Fn([f32; 2]) -> [f32; 2]) -> [[f32; 2]; 4] {
    let wag = p.tail_wag.to_radians().sin();
    let (root, c1, c2, tip) = match p.mode {
        BodyMode::Stand => (
            [54.0, 110.0],
            [28.0, 112.0],
            [12.0, 88.0 - wag * 4.5],
            [28.0, 62.0 - wag * 7.5],
        ),
        BodyMode::Sit => {
            let ant = p.hind_antenna;
            let rest = (
                [78.0, 136.0],
                [42.0, 144.0 + wag],
                [148.0 + wag * 3.0, 147.0],
                [168.0 + wag * 4.0, 138.0],
            );
            let groom = (
                [72.0, 138.0],
                [48.0, 144.0 + wag],
                [26.0, 145.5 + wag],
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
            [50.0, 130.0],
            [20.0, 138.0],
            [70.0, 143.0 + wag],
            [130.0, 145.0 + wag * 2.0],
        ),
    };
    let mut root = squash_pt(root);
    let mut c1 = rotate_pt(squash_pt(c1), (root[0], root[1]), p.tail_lift);
    let mut c2 = rotate_pt(squash_pt(c2), (root[0], root[1]), p.tail_lift);
    let mut tip = rotate_pt(squash_pt(tip), (root[0], root[1]), p.tail_lift);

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

fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn rotate_pt(pt: [f32; 2], pivot: (f32, f32), degrees: f32) -> [f32; 2] {
    let rad = degrees.to_radians();
    let (s, c) = rad.sin_cos();
    let dx = pt[0] - pivot.0;
    let dy = pt[1] - pivot.1;
    [pivot.0 + dx * c - dy * s, pivot.1 + dx * s + dy * c]
}

#[derive(Debug, Clone, Copy, Default)]
struct LegVel {
    hip: [f32; 2],
    knee: [f32; 2],
    paw: [f32; 2],
    width: f32,
    paw_spread: f32,
    pad_vis: f32,
}

/// 弹簧阻尼速度状态，与 `RigPose` 连续字段一一对应。
#[derive(Debug, Clone, Copy, Default)]
struct RigVel {
    pelvis: [f32; 2],
    chest: [f32; 2],
    neck: [f32; 2],
    head: [f32; 2],
    head_tilt: f32,
    body_squash: f32,
    torso_belly_drop: f32,
    torso_back_arch: f32,
    sit_blend: f32,
    lie_blend: f32,
    dangle: f32,
    legs: [LegVel; 4],
    tail: [[f32; 2]; 4],
    ear_l: f32,
    ear_r: f32,
    gaze_x: f32,
    gaze_y: f32,
    pupil_scale: f32,
    tongue_out: f32,
    fur_puff: f32,
    hind_antenna: f32,
    facing_scale: f32,
}

/// 连续 Active Ragdoll 骨骼物理混合器：
/// - 任何动作切换、打断都保留当前位置与速度，绝不突兀回弹；
/// - 响应窗口移动/拖拽产生的加速度与落地/摸头冲量；
/// - 悬空拖拽时四肢和尾巴降低刚度并带轻欠阻尼，呈现自然布娃娃摆荡。
#[derive(Debug, Clone)]
pub struct RigBlender {
    current: Option<RigPose>,
    vel: RigVel,
}

impl Default for RigBlender {
    fn default() -> Self {
        Self::new()
    }
}

impl RigBlender {
    pub fn new() -> Self {
        Self {
            current: None,
            vel: RigVel::default(),
        }
    }

    /// 重置内部状态（例如开箱传送出场时）。
    pub fn reset(&mut self) {
        self.current = None;
        self.vel = RigVel::default();
    }

    /// 注入瞬时物理冲量（例如松手落地缓冲、扑落着地、被摸头弹一下）。
    /// `dx`/`dy` 为逻辑像素/秒的速度增量，`tilt_deg` 为头部角速度增量。
    pub fn apply_impulse(&mut self, dx: f32, dy: f32, tilt_deg: f32) {
        if self.current.is_none() {
            return;
        }
        let sign = self
            .current
            .map(|c| if c.facing_scale < 0.0 { -1.0 } else { 1.0 })
            .unwrap_or(1.0);
        let ldx = dx * sign;
        self.vel.pelvis[0] += ldx * 0.55;
        self.vel.pelvis[1] += dy * 0.55;
        self.vel.chest[0] += ldx * 0.45;
        self.vel.chest[1] += dy * 0.45;
        self.vel.head[0] += ldx * 0.35;
        self.vel.head[1] += dy * 0.65;
        self.vel.head_tilt += tilt_deg;
        self.vel.body_squash -= (dy / 450.0).clamp(-1.8, 1.8);
        for i in 0..4 {
            self.vel.legs[i].paw[0] += ldx * 0.7;
            self.vel.legs[i].paw[1] += dy * 0.25;
            self.vel.legs[i].knee[0] += ldx * 0.5;
        }
        for i in 1..4 {
            let weight = i as f32 * 0.45;
            self.vel.tail[i][0] += ldx * weight;
            self.vel.tail[i][1] += dy * weight * 0.6;
        }
    }

    /// 骨骼是否仍在惯性过渡或摆荡中（为真时 World 维持 60fps 渲染）。
    pub fn is_settling(&self) -> bool {
        let Some(cur) = self.current else {
            return false;
        };
        let v = &self.vel;
        let speed_sq = v.pelvis[0] * v.pelvis[0]
            + v.pelvis[1] * v.pelvis[1]
            + v.head[0] * v.head[0]
            + v.head[1] * v.head[1]
            + v.tail[3][0] * v.tail[3][0]
            + v.tail[3][1] * v.tail[3][1]
            + v.legs[0].paw[0] * v.legs[0].paw[0]
            + v.legs[2].paw[1] * v.legs[2].paw[1];
        speed_sq > 12.0
            || v.facing_scale.abs() > 0.08
            || (cur.facing_scale.abs() - 1.0).abs() > 0.02
            || cur.dangle > 0.02
    }

    /// 推进一拍弹簧混合（无外力加速度）。
    pub fn step(&mut self, target: RigPose, dt_ms: f32) -> RigPose {
        self.step_with_forces(target, dt_ms, [0.0, 0.0])
    }

    /// 推进一拍带外力加速度的 Active Ragdoll 混合：
    /// `world_accel` 为窗口在屏幕坐标系下的加速度（逻辑像素/秒²），会向四肢、躯干与尾巴注入反向惯性力。
    pub fn step_with_forces(
        &mut self,
        target: RigPose,
        dt_ms: f32,
        world_accel: [f32; 2],
    ) -> RigPose {
        if dt_ms <= 0.0 || dt_ms >= 250.0 {
            self.current = Some(target);
            self.vel = RigVel::default();
            return target;
        }
        let Some(mut cur) = self.current else {
            self.current = Some(target);
            self.vel = RigVel::default();
            return target;
        };

        let dt = (dt_ms / 1000.0).min(0.05);
        let dangling = target.dangle > 0.15 || cur.dangle > 0.15;
        let sleeping = target.lie_blend > 0.7 && !dangling;

        // 窗口加减速反向惯性注入到局部坐标系（猫拖拽/奔跑/急刹时的布娃娃甩动来源）
        let ax_screen = world_accel[0].clamp(-2200.0, 2200.0);
        let ay_screen = world_accel[1].clamp(-2200.0, 2200.0);
        let sign = if cur.facing_scale < 0.0 { -1.0 } else { 1.0 };
        let ax = -ax_screen * sign;
        let ay = -ay_screen;
        if ax.abs() > 1.0 || ay.abs() > 1.0 {
            let inertia = if dangling { 0.42 } else { 0.14 };
            self.vel.pelvis[0] += ax * inertia * 0.55 * dt;
            self.vel.pelvis[1] += ay * inertia * 0.45 * dt;
            self.vel.head[0] += ax * inertia * 0.25 * dt;
            self.vel.head_tilt += (-ax * 0.018 * inertia).clamp(-140.0, 140.0) * dt;
            for i in 0..4 {
                let limb_gain = if dangling { 0.78 } else { 0.12 };
                self.vel.legs[i].paw[0] += ax * limb_gain * dt;
                self.vel.legs[i].paw[1] += ay * limb_gain * 0.45 * dt;
                self.vel.legs[i].knee[0] += ax * limb_gain * 0.55 * dt;
            }
            for i in 1..4 {
                let tail_gain = (i as f32) * if dangling { 0.34 } else { 0.14 };
                self.vel.tail[i][0] += ax * tail_gain * dt;
                self.vel.tail[i][1] += ay * tail_gain * 0.45 * dt;
            }
        }

        // 可变刚度与阻尼：悬空拖拽时四肢和尾巴呈现柔软欠阻尼布娃娃感；正常时干脆不拖泥带水
        let w_body = if dangling {
            11.0
        } else if sleeping {
            10.0
        } else {
            15.0
        };
        let w_head = if dangling { 14.5 } else { 19.0 };
        let w_limb = if dangling { 8.0 } else { 17.5 };
        let w_tail = if dangling {
            6.5
        } else if sleeping {
            8.5
        } else {
            12.0
        };
        let zeta_limb = if dangling { 0.55 } else { 1.0 };
        let zeta_tail = if dangling { 0.52 } else { 0.82 };
        let w_gaze = 26.0;
        let w_turn = 36.0;

        spring2(
            &mut cur.pelvis,
            &mut self.vel.pelvis,
            target.pelvis,
            w_body,
            dt,
        );
        spring2(
            &mut cur.chest,
            &mut self.vel.chest,
            target.chest,
            w_body,
            dt,
        );
        spring2(&mut cur.neck, &mut self.vel.neck, target.neck, w_head, dt);
        spring2(&mut cur.head, &mut self.vel.head, target.head, w_head, dt);
        spring1(
            &mut cur.head_tilt,
            &mut self.vel.head_tilt,
            target.head_tilt,
            w_head,
            dt,
        );
        spring1(
            &mut cur.body_squash,
            &mut self.vel.body_squash,
            target.body_squash,
            w_body,
            dt,
        );
        spring1(
            &mut cur.torso_belly_drop,
            &mut self.vel.torso_belly_drop,
            target.torso_belly_drop,
            w_body,
            dt,
        );
        spring1(
            &mut cur.torso_back_arch,
            &mut self.vel.torso_back_arch,
            target.torso_back_arch,
            w_body,
            dt,
        );
        spring1(
            &mut cur.sit_blend,
            &mut self.vel.sit_blend,
            target.sit_blend,
            w_body,
            dt,
        );
        spring1(
            &mut cur.lie_blend,
            &mut self.vel.lie_blend,
            target.lie_blend,
            w_body,
            dt,
        );
        spring1(
            &mut cur.dangle,
            &mut self.vel.dangle,
            target.dangle,
            16.0,
            dt,
        );

        for i in 0..4 {
            let v = &mut self.vel.legs[i];
            spring2(
                &mut cur.legs[i].hip,
                &mut v.hip,
                target.legs[i].hip,
                w_body,
                dt,
            );
            damped_spring2(
                &mut cur.legs[i].knee,
                &mut v.knee,
                target.legs[i].knee,
                w_limb,
                zeta_limb,
                dt,
            );
            damped_spring2(
                &mut cur.legs[i].paw,
                &mut v.paw,
                target.legs[i].paw,
                w_limb,
                zeta_limb,
                dt,
            );
            spring1(
                &mut cur.legs[i].width,
                &mut v.width,
                target.legs[i].width,
                w_body,
                dt,
            );
            spring1(
                &mut cur.legs[i].paw_spread,
                &mut v.paw_spread,
                target.legs[i].paw_spread,
                w_head,
                dt,
            );
            spring1(
                &mut cur.legs[i].pad_vis,
                &mut v.pad_vis,
                target.legs[i].pad_vis,
                w_head,
                dt,
            );
        }
        for i in 0..4 {
            if i == 0 {
                spring2(
                    &mut cur.tail[0],
                    &mut self.vel.tail[0],
                    target.tail[0],
                    w_body,
                    dt,
                );
            } else {
                damped_spring2(
                    &mut cur.tail[i],
                    &mut self.vel.tail[i],
                    target.tail[i],
                    w_tail,
                    zeta_tail,
                    dt,
                );
            }
        }

        spring1(
            &mut cur.ear_l,
            &mut self.vel.ear_l,
            target.ear_l,
            w_head,
            dt,
        );
        spring1(
            &mut cur.ear_r,
            &mut self.vel.ear_r,
            target.ear_r,
            w_head,
            dt,
        );
        spring1(
            &mut cur.gaze_x,
            &mut self.vel.gaze_x,
            target.gaze_x,
            w_gaze,
            dt,
        );
        spring1(
            &mut cur.gaze_y,
            &mut self.vel.gaze_y,
            target.gaze_y,
            w_gaze,
            dt,
        );
        spring1(
            &mut cur.pupil_scale,
            &mut self.vel.pupil_scale,
            target.pupil_scale,
            w_gaze,
            dt,
        );
        spring1(
            &mut cur.tongue_out,
            &mut self.vel.tongue_out,
            target.tongue_out,
            w_head,
            dt,
        );
        spring1(
            &mut cur.fur_puff,
            &mut self.vel.fur_puff,
            target.fur_puff,
            w_head,
            dt,
        );
        spring1(
            &mut cur.hind_antenna,
            &mut self.vel.hind_antenna,
            target.hind_antenna,
            w_body,
            dt,
        );
        spring1(
            &mut cur.facing_scale,
            &mut self.vel.facing_scale,
            target.facing_scale,
            w_turn,
            dt,
        );
        cur.facing_scale = cur.facing_scale.clamp(-1.0, 1.0);

        // 眨眼、腮红、捂眼、舔毛相位与离散属性直接对齐目标，不拖泥带水。
        cur.eye_open = target.eye_open;
        cur.eye_l = target.eye_l;
        cur.eye_r = target.eye_r;
        cur.blush = target.blush;
        cur.lick_phase = target.lick_phase;
        cur.cover_eyes = target.cover_eyes;
        cur.cover_peek = target.cover_peek;
        cur.ground_alpha = target.ground_alpha;
        cur.landing_dust = target.landing_dust;
        cur.panic_run = target.panic_run;
        cur.emotion = target.emotion;
        cur.collar = target.collar;
        cur.flip = cur.facing_scale < 0.0;
        cur.prop = target.prop;

        self.current = Some(cur);
        cur
    }
}

/// 精确解析解临界阻尼弹簧（无超调、帧率无关）。
#[inline]
fn spring1(x: &mut f32, v: &mut f32, target: f32, omega: f32, dt: f32) {
    let diff = *x - target;
    let exp = (-omega * dt).exp();
    let new_x = target + (diff + (*v + omega * diff) * dt) * exp;
    let new_v = (*v - omega * (*v + omega * diff) * dt) * exp;
    *x = if new_x.is_finite() { new_x } else { target };
    *v = if new_v.is_finite() { new_v } else { 0.0 };
}

#[inline]
fn spring2(x: &mut [f32; 2], v: &mut [f32; 2], target: [f32; 2], omega: f32, dt: f32) {
    spring1(&mut x[0], &mut v[0], target[0], omega, dt);
    spring1(&mut x[1], &mut v[1], target[1], omega, dt);
}

/// 支持欠阻尼（`zeta < 1.0`）的半隐式阻尼弹簧，用于悬空布娃娃垂腿与物理尾巴摆荡。
#[inline]
fn damped_spring1(x: &mut f32, v: &mut f32, target: f32, omega: f32, zeta: f32, dt: f32) {
    if zeta >= 0.99 {
        spring1(x, v, target, omega, dt);
        return;
    }
    let f = 1.0 + 2.0 * dt * zeta * omega;
    let oo = omega * omega;
    let hoo = dt * oo;
    let hhoo = dt * hoo;
    let det_inv = 1.0 / (f + hhoo);
    let new_x = (f * *x + dt * *v + hhoo * target) * det_inv;
    let new_v = (*v + hoo * (target - *x)) * det_inv;
    *x = if new_x.is_finite() { new_x } else { target };
    *v = if new_v.is_finite() { new_v } else { 0.0 };
}

#[inline]
fn damped_spring2(
    x: &mut [f32; 2],
    v: &mut [f32; 2],
    target: [f32; 2],
    omega: f32,
    zeta: f32,
    dt: f32,
) {
    damped_spring1(&mut x[0], &mut v[0], target[0], omega, zeta, dt);
    damped_spring1(&mut x[1], &mut v[1], target[1], omega, zeta, dt);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_smoothly_interpolates_across_body_modes_without_snap() {
        let mut blender = RigBlender::new();
        let stand = RigPose::from_pose(&Pose {
            mode: BodyMode::Stand,
            ..Pose::default()
        });
        let sit = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            ..Pose::default()
        });

        let r0 = blender.step(stand, 16.0);
        assert_eq!(r0.sit_blend, 0.0);

        // 切到 Sit 后第 1 帧应该在中间过渡，而不是瞬间跳到 1.0。
        let r1 = blender.step(sit, 16.0);
        assert!(
            r1.sit_blend > 0.01 && r1.sit_blend < 0.5,
            "sit_blend should transition smoothly, got {}",
            r1.sit_blend
        );
        assert!(
            r1.pelvis[1] > stand.pelvis[1] && r1.pelvis[1] < sit.pelvis[1],
            "pelvis y should blend between stand and sit"
        );

        // 持续推进 500ms 后应贴近坐姿目标。
        let mut r = r1;
        for _ in 0..30 {
            r = blender.step(sit, 16.0);
        }
        assert!(
            (r.sit_blend - 1.0).abs() < 0.02,
            "should settle near sit, got {}",
            r.sit_blend
        );
    }

    #[test]
    fn facing_scale_turns_smoothly_without_instant_mirror() {
        let mut blender = RigBlender::new();
        let right = RigPose::from_pose(&Pose {
            flip: false,
            ..Pose::default()
        });
        let left = RigPose::from_pose(&Pose {
            flip: true,
            ..Pose::default()
        });
        let r0 = blender.step(right, 16.0);
        assert_eq!(r0.facing_scale, 1.0);

        let r1 = blender.step(left, 16.0);
        assert!(
            r1.facing_scale < 0.99 && r1.facing_scale > -0.99,
            "turn should transition smoothly, got {}",
            r1.facing_scale
        );

        let mut r = r1;
        for _ in 0..25 {
            r = blender.step(left, 16.0);
        }
        assert!(
            (r.facing_scale - (-1.0)).abs() < 0.03,
            "should settle at -1.0, got {}",
            r.facing_scale
        );
    }

    #[test]
    fn ragdoll_dangle_swings_limbs_under_drag_acceleration() {
        let mut blender = RigBlender::new();
        let dangle = RigPose::from_pose(&Pose {
            dangle: 1.0,
            ..Pose::default()
        });
        let r0 = blender.step(dangle, 16.0);
        // 向右猛拖窗口（+X 加速度）时，悬空垂腿与尾巴应向左（-X）反向甩动。
        let r1 = blender.step_with_forces(dangle, 16.0, [1500.0, 0.0]);
        let r2 = blender.step_with_forces(dangle, 16.0, [1500.0, 0.0]);
        assert!(
            r2.legs[0].paw[0] < r0.legs[0].paw[0] - 0.5,
            "dangling paw should lag behind drag: before={}, after={}",
            r0.legs[0].paw[0],
            r2.legs[0].paw[0]
        );
        assert!(
            r2.tail[3][0] < r0.tail[3][0] - 0.5,
            "dangling tail should lag behind drag: before={}, after={}",
            r0.tail[3][0],
            r2.tail[3][0]
        );
        assert!(r1.dangle > 0.9);
    }

    #[test]
    fn hind_antenna_raises_near_hind_paw_high_above_pelvis() {
        let normal = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            hind_antenna: 0.0,
            ..Pose::default()
        });
        let antenna = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            hind_antenna: 1.0,
            head_dip: 0.8,
            tongue_out: 1.0,
            ..Pose::default()
        });
        assert!(antenna.legs[2].paw[1] < normal.legs[2].paw[1] - 80.0);
        assert!(antenna.legs[2].pad_vis > 0.9);
        assert!(antenna.legs[2].paw_spread > 0.8);
    }
}

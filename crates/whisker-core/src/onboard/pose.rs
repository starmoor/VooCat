//! 首次开箱各幕的猫体姿态合成与道具视觉状态计算。

use super::*;

impl OnboardState {
    /// 这一刻猫的姿态。
    pub fn pose(&self, base: &Pose) -> Pose {
        let mut p = *base;
        p.flip = self.facing_left;
        p.collar = if self.named {
            Collar::FishTag
        } else {
            Collar::None
        };
        let sec = self.act_ms as f32 / 1000.0;
        match self.act {
            OnboardAct::Package => {
                p.mode = BodyMode::Stand;
                p.emotion = Emotion::Panic;
                p.fur_puff = 1.0;
                p.ear_l = -26.0;
                p.ear_r = 26.0;
                p.eye_open = 1.0;
                p.pupil_scale = 0.30;
                p.paw_spread = 1.0;
                match self.package.phase() {
                    PackagePhase::Darting(d) => {
                        if let Some(u) = self.package.dart_landing_progress() {
                            // 窜出落地压扁缓冲并扬尘
                            let c = (u * std::f32::consts::PI).sin().max(0.0);
                            p.body_squash = 1.0 - 0.24 * c;
                            p.body_dy = 7.0 * c;
                            p.spine_arch = 0.55 + 0.30 * c;
                            p.body_tilt = 7.0 * c;
                            p.mouth_open = 0.72 * (1.0 - 0.4 * u);
                            p.tail_lift = 24.0;
                            p.ground_alpha = 0.85;
                            p.landing_dust = (1.0 - u) * 0.85;
                        } else {
                            // 爆发式真猫窜出：上升仰身伸爪蹬腿、下降俯冲伸爪探地，滞空严禁带地面影子
                            let climb = (-d.vy / 520.0).clamp(-1.0, 1.0);
                            let ascend = climb.max(0.0);
                            let descend = (-climb).max(0.0);
                            let apex = (1.0 - climb.abs()).max(0.0);
                            let stride = (sec * 36.0).sin();
                            p.spine_arch = -0.20 * ascend + 0.24 * apex - 0.12 * descend;
                            p.body_tilt = -22.0 * ascend + 20.0 * descend;
                            p.body_squash = 1.12 * ascend + 0.98 * apex + 1.04 * descend;
                            p.spine_stretch = 0.85 * ascend + 0.30 * apex + 0.60 * descend;
                            p.limb_stretch = 0.88 * ascend + 0.25 * apex + 0.70 * descend;
                            p.neck_stretch = 0.60 * ascend + 0.20 * apex + 0.40 * descend;
                            p.body_dy = -5.0 * ascend - 2.0 * apex + 1.5 * descend;
                            p.leg_dx = [
                                20.0 + stride * 3.0,
                                17.0 - stride * 3.0,
                                -19.0 - stride * 3.0,
                                -16.0 + stride * 3.0,
                            ];
                            p.leg_lift = [
                                18.0 * ascend + 8.0 * apex - 1.5 * descend,
                                16.0 * ascend + 7.0 * apex - 1.0 * descend,
                                13.0 * ascend + 8.0 * apex + 13.0 * descend,
                                11.0 * ascend + 7.0 * apex + 11.0 * descend,
                            ];
                            p.panic_run = 1.0;
                            p.mouth_open = 0.88;
                            p.tail_lift = -2.0 * ascend + 10.0 * apex + 22.0 * descend;
                            p.tail_wag = (sec * 28.0).sin() * 18.0;
                            p.ground_alpha = 0.0;
                            p.landing_dust = 0.0;
                        }
                    }
                    _ => {
                        // 开盖瞬间在盒内缩身蹬腿蓄力 -> 惊恐炸毛弹起
                        let pop = self.package.open_progress();
                        p.spine_arch = 0.88 * pop;
                        p.body_squash = 0.82 + 0.36 * (pop * std::f32::consts::PI).sin();
                        p.body_dy = 14.0 * (1.0 - pop) - 18.0 * (pop * std::f32::consts::PI).sin();
                        p.mouth_open = 0.88 * pop;
                        p.tail_lift = 30.0;
                        p.ground_alpha =
                            if matches!(self.package.phase(), PackagePhase::Dropping { .. }) {
                                0.0
                            } else {
                                0.85
                            };
                    }
                }
            }
            OnboardAct::Flee => {
                p.emotion = Emotion::Panic;
                if self.act_ms < FLEE_FREEZE_MS {
                    // 落地瞬间惊恐炸毛弓背定住（汤姆猫式触电弹跳）
                    let u = self.act_ms as f32 / FLEE_FREEZE_MS as f32;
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
                } else if self.flee.is_moving() {
                    // 炸毛窜跳躲避：随疲劳逐渐放慢步频与弓背，离地即零地面影子
                    let tired = self.flee.tired_ratio();
                    let air = self.flee.hop_air_ratio();
                    let climb = self.flee.hop_climb_sign();
                    let ascend = climb.max(0.0);
                    let descend = (-climb).max(0.0);
                    let fresh = 1.0 - 0.45 * tired;
                    let freq = 34.0 - 14.0 * tired;
                    let stride = (sec * freq).sin();
                    p.mode = BodyMode::Stand;
                    p.leg_dx = [
                        stride * 10.0 * (1.0 - air) + (18.0 * ascend + 16.0 * descend) * air,
                        -stride * 10.0 * (1.0 - air) + (15.0 * ascend + 13.0 * descend) * air,
                        -stride * 10.0 * (1.0 - air) - (18.0 * ascend + 11.0 * descend) * air,
                        stride * 10.0 * (1.0 - air) - (15.0 * ascend + 9.0 * descend) * air,
                    ];
                    p.leg_lift = [
                        stride.max(0.0) * 8.0 * (1.0 - air) + (17.0 * ascend - 1.5 * descend) * air,
                        (-stride).max(0.0) * 8.0 * (1.0 - air)
                            + (15.0 * ascend - 1.0 * descend) * air,
                        (-stride).max(0.0) * 7.0 * (1.0 - air)
                            + (11.0 * ascend + 12.0 * descend) * air,
                        stride.max(0.0) * 7.0 * (1.0 - air) + (9.0 * ascend + 10.0 * descend) * air,
                    ];
                    p.fur_puff = 1.0 - 0.18 * tired;
                    p.panic_run = 1.0 - 0.55 * tired;
                    p.spine_arch = (0.55 - 0.22 * tired) * (1.0 - 0.65 * air) - 0.18 * ascend * air;
                    p.body_tilt = (-22.0 * ascend + 19.0 * descend) * air + 6.0 * (1.0 - air);
                    p.body_dy = -4.0 * air - (sec * freq).cos().abs() * 2.0 * (1.0 - air);
                    p.body_squash = 1.06 + 0.08 * air;
                    p.spine_stretch = (0.28 + 0.54 * air) * fresh;
                    p.limb_stretch = (0.26 + 0.58 * air) * fresh;
                    p.neck_stretch = (0.20 + 0.36 * air) * fresh;
                    p.ear_l = -26.0 + 4.0 * tired;
                    p.ear_r = 23.0 - 4.0 * tired;
                    p.eye_open = 1.0;
                    p.pupil_scale = 0.34;
                    p.mouth_open = 0.72 - 0.30 * tired;
                    p.paw_spread = 1.0;
                    p.tail_lift = (22.0 - 6.0 * tired) * (1.0 - ascend * air);
                    p.tail_wag = (sec * (24.0 - 8.0 * tired)).sin() * 18.0;
                    p.ground_alpha = if air > 0.04 {
                        0.0
                    } else {
                        (0.70 * (1.0 - air / 0.04)).clamp(0.0, 0.70)
                    };
                    p.landing_dust = if air <= 0.04 {
                        0.5 * (1.0 - 0.5 * tired) * (1.0 - air / 0.04)
                    } else {
                        0.0
                    };
                } else {
                    // 停步戒备或跑累喘气
                    let tired = self.flee.tired_ratio();
                    p.mode = BodyMode::Sit;
                    p.eye_open = 1.0;
                    p.pupil_scale = 0.38 + 0.14 * tired;
                    p.tail_lift = -10.0;
                    if self.flee.is_exhausted() {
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
            OnboardAct::Calm => {
                p.emotion = Emotion::Curious;
                if self.act_ms < CALM_LOOK_MS {
                    // 分阶段顺毛：收嘴 -> 落腿收弓背 -> 舒耳 -> 顺毛（再叠合 RigBlender 慢弹簧）。
                    let u = (self.act_ms as f32 / CALM_LOOK_MS as f32).clamp(0.0, 1.0);
                    let smooth = |x: f32| {
                        let c = x.clamp(0.0, 1.0);
                        c * c * (3.0 - 2.0 * c)
                    };
                    let s_mouth = smooth(u / 0.30);
                    let s_leg = smooth((u - 0.15) / 0.40);
                    let s_ear = smooth((u - 0.30) / 0.45);
                    let s_fur = smooth((u - 0.40) / 0.60);
                    let lerp = |a: f32, b: f32, s: f32| a + (b - a) * s;
                    p.mode = BodyMode::Sit;
                    p.mouth_open = lerp(0.68, 0.0, s_mouth);
                    p.spine_arch = lerp(0.42, 0.0, s_leg);
                    p.paw_spread = lerp(0.85, 0.0, s_leg);
                    p.body_squash = lerp(0.90, 1.0, s_leg);
                    p.ear_l = lerp(-22.0, 4.0, s_ear);
                    p.ear_r = lerp(22.0, -4.0, s_ear);
                    p.head_tilt = lerp(0.0, 7.0, s_ear);
                    p.pupil_scale = lerp(0.38, 1.15, s_ear);
                    p.fur_puff = lerp(0.78, 0.0, s_fur);
                    p.tail_lift = lerp(-10.0, 0.0, s_fur);
                } else {
                    p.mode = BodyMode::Stand;
                    let stride = (sec * 10.0).sin();
                    p.leg_dx = [stride * 5.0, -stride * 5.0, -stride * 5.0, stride * 5.0];
                    p.leg_lift = [
                        stride.max(0.0) * 3.5,
                        (-stride).max(0.0) * 3.5,
                        (-stride).max(0.0) * 3.0,
                        stride.max(0.0) * 3.0,
                    ];
                    p.head_dy = 4.0;
                }
            }
            OnboardAct::Nameplate => {
                p.mode = BodyMode::Sit;
                p.gaze_x = 0.0;
                p.gaze_y = -0.75;
                let twitch = self.nameplate.ear_twitch();
                p.ear_l = 4.0 + twitch;
                p.ear_r = 4.0 - twitch * 0.5;
                if self.outro_ms.is_some() && self.named {
                    p.emotion = Emotion::Happy;
                    p.blush = 1.0;
                    p.head_tilt = 8.0;
                } else {
                    p.emotion = Emotion::Curious;
                }
            }
            OnboardAct::Call => {
                p.mode = BodyMode::Sit;
                p.eye_l = 1.0;
                p.eye_r = 1.0;
                if self.call_busy {
                    // 呼叫中：加快节奏连贯舔毛（约 0.95 秒一舔），闭眼专心接收信号
                    let (dip, hdx, hdy, tilt, tongue, lick_p, _leg_push, _) =
                        crate::pose::groom_lick_cycle(sec, 0.95, 0.28, false);
                    p.hind_antenna = 1.0;
                    p.paw_spread = 1.0;
                    p.head_dip = dip;
                    p.head_dx = hdx;
                    p.head_dy = hdy;
                    p.head_tilt = tilt;
                    p.tongue_out = tongue;
                    p.lick_phase = lick_p;
                    p.eye_open = 0.0;
                    p.gaze_x = -0.92;
                    p.gaze_y = 0.92;
                    p.ear_l = -8.5 + (sec * 6.0).sin() * 7.0;
                    p.ear_r = -6.0 - (sec * 6.0).sin() * 7.0;
                    p.tail_lift = 3.0;
                    p.fur_puff = 0.35;
                } else if self.signal >= 0.5 {
                    p.emotion = Emotion::Happy;
                    p.hind_antenna = 0.0;
                    p.head_dip = 0.0;
                    p.tongue_out = 0.0;
                    p.eye_open = 1.0;
                    p.ear_l = 8.0;
                    p.ear_r = 8.0;
                    p.tail_lift = 16.0;
                    p.blush = 0.85;
                    p.pupil_scale = 1.25;
                } else if self.outro_ms.is_some() {
                    p.hind_antenna = 0.0;
                    p.head_dip = 0.0;
                    p.tongue_out = 0.0;
                    p.ear_l = -10.0;
                    p.ear_r = -10.0;
                } else {
                    // 等待连线：自然节奏的真实舔毛循环（每 3 下舔毛后短暂停顿再继续），
                    // 低头凑近 -> 伸舌向上顺毛舔 -> 收舌回位；眼神始终锁定舔毛部位不乱瞟。
                    let (dip, hdx, hdy, tilt, tongue, lick_p, leg_push, eye_open) =
                        crate::pose::groom_lick_cycle(sec, 1.45, 0.30, true);
                    p.hind_antenna = (0.95 + leg_push * 0.04).clamp(0.0, 1.0);
                    p.paw_spread = 0.85;
                    p.head_dip = dip;
                    p.head_dx = hdx;
                    p.head_dy = hdy;
                    p.head_tilt = tilt;
                    p.tongue_out = tongue;
                    p.lick_phase = lick_p;
                    p.eye_open = eye_open;
                    p.gaze_x = -0.92;
                    p.gaze_y = 0.92;
                    p.ear_l = -12.5 + (sec * 1.8).sin() * 4.5;
                    p.ear_r = -8.0 - (sec * 1.8).sin() * 4.5;
                    p.fur_puff = 0.35;
                }
            }
            OnboardAct::Settle => {
                p.emotion = Emotion::Happy;
                if self.act_ms < SETTLE_WALK_MS {
                    p.mode = BodyMode::Stand;
                    p.prop = Prop::None;
                    let stride = (sec * 10.5).sin();
                    p.leg_dx = [stride * 5.0, -stride * 5.0, -stride * 5.0, stride * 5.0];
                    p.leg_lift = [
                        stride.max(0.0) * 3.5,
                        (-stride).max(0.0) * 3.5,
                        (-stride).max(0.0) * 3.0,
                        stride.max(0.0) * 3.0,
                    ];
                    p.ear_l = 6.0;
                    p.ear_r = 6.0;
                    p.tail_lift = 18.0;
                } else if self.act_ms < SETTLE_PEEK_MS {
                    p.mode = BodyMode::Lie;
                    p.prop = Prop::Nest;
                    p.ear_l = 6.0;
                    p.ear_r = 6.0;
                    p.blush = 0.65;
                    p.tail_wag = (sec * 3.0).sin() * 6.0;
                } else {
                    p.mode = BodyMode::Stand;
                    p.prop = Prop::Nest;
                    p.body_squash = 1.14;
                    p.spine_arch = -0.45;
                    p.tail_lift = 18.0;
                }
            }
        }
        p.sanitized()
    }

    /// 这一刻开箱道具的渲染参数。
    pub fn visual(&self) -> OnboardVisual {
        let sec = self.act_ms as f32 / 1000.0;
        match self.act {
            OnboardAct::Package => {
                let (show_cat, package) = self.package.visual(self.package_note());
                OnboardVisual {
                    show_cat,
                    package,
                    tag: None,
                    call: None,
                }
            }
            OnboardAct::Flee | OnboardAct::Calm | OnboardAct::Settle => OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: None,
            },
            OnboardAct::Nameplate => OnboardVisual {
                show_cat: true,
                package: Some(PackageVisual {
                    lift: 0.0,
                    squash: 1.0,
                    tilt: 0.0,
                    open: 1.0,
                    dust: 0.0,
                    offset_x: -36.0,
                    show_label: true,
                    note: self.package_note(),
                    in_front_of_cat: false,
                }),
                tag: Some(self.nameplate.visual()),
                call: None,
            },
            OnboardAct::Call => OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: Some(CallVisual {
                    phase: sec * if self.call_busy { 2.4 } else { 1.1 },
                    signal: self.signal,
                    calling: self.call_busy,
                }),
            },
        }
    }

    fn package_note(&self) -> Option<String> {
        (!self.shipping_note.is_empty()).then(|| self.shipping_note.clone())
    }
}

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
                            // 汤姆猫式低平飞扑窜出：前爪前伸、后腿后蹬、身体随竖直速度俯仰
                            let climb = (-d.vy / 520.0).clamp(-1.0, 1.0);
                            let stride = (sec * 36.0).sin();
                            p.spine_arch = 0.22 - 0.30 * climb.max(0.0);
                            p.body_tilt = 12.0 - climb * 16.0;
                            p.body_squash = 1.14;
                            p.spine_stretch = 0.85;
                            p.limb_stretch = 0.85;
                            p.neck_stretch = 0.65;
                            p.body_dy = -6.0;
                            p.leg_dx = [
                                18.0 + stride * 4.0,
                                15.0 - stride * 4.0,
                                -17.0 - stride * 4.0,
                                -14.0 + stride * 4.0,
                            ];
                            p.leg_lift = [16.0, 14.0, 15.0, 13.0];
                            p.panic_run = 1.0;
                            p.mouth_open = 0.88;
                            p.tail_lift = 22.0;
                            p.tail_wag = (sec * 28.0).sin() * 18.0;
                            p.ground_alpha = 0.18;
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
                    // 炸毛窜跳躲避：随疲劳逐渐放慢步频与弓背，腾空时收起落地阴影
                    let tired = self.flee.tired_ratio();
                    let air = self.flee.hop_air_ratio();
                    let climb = self.flee.hop_climb_sign();
                    let freq = 34.0 - 14.0 * tired;
                    let stride = (sec * freq).sin();
                    p.mode = BodyMode::Stand;
                    p.leg_dx = [stride * 11.5, -stride * 11.5, -stride * 11.0, stride * 11.0];
                    p.leg_lift = [
                        stride.max(0.0) * 9.0 + air * 4.0,
                        (-stride).max(0.0) * 9.0 + air * 4.0,
                        (-stride).max(0.0) * 8.0 + air * 3.0,
                        stride.max(0.0) * 8.0 + air * 3.0,
                    ];
                    p.fur_puff = 1.0 - 0.18 * tired;
                    p.panic_run = 1.0 - 0.55 * tired;
                    p.spine_arch = 0.65 - 0.22 * tired;
                    p.body_tilt = 10.0 - climb * 14.0 * air;
                    p.body_dy = -5.0 - (sec * freq).cos().abs() * 2.5;
                    p.body_squash = 1.10 + air * 0.06;
                    p.spine_stretch = (0.38 + 0.34 * air) * (1.0 - 0.55 * tired);
                    p.limb_stretch = (0.35 + 0.35 * air) * (1.0 - 0.50 * tired);
                    p.neck_stretch = 0.25 * (1.0 - 0.50 * tired);
                    p.ear_l = -26.0 + 4.0 * tired;
                    p.ear_r = 23.0 - 4.0 * tired;
                    p.eye_open = 1.0;
                    p.pupil_scale = 0.34;
                    p.mouth_open = 0.72 - 0.30 * tired;
                    p.paw_spread = 1.0;
                    p.tail_lift = 24.0 - 6.0 * tired;
                    p.tail_wag = (sec * (24.0 - 8.0 * tired)).sin() * 18.0;
                    p.ground_alpha = (0.70 * (1.0 - 0.75 * air)).clamp(0.15, 0.70);
                    p.landing_dust = if air < 0.18 {
                        0.5 * (1.0 - 0.5 * tired)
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
                let twitch = if self.engrave_ms < ENGRAVE_ANIM_MS {
                    let t = self.engrave_ms as f32 / ENGRAVE_ANIM_MS as f32;
                    (t * std::f32::consts::PI).sin() * 8.0
                } else {
                    0.0
                };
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
            OnboardAct::Nameplate => {
                let engrave = (self.engrave_ms as f32 / ENGRAVE_ANIM_MS as f32).clamp(0.0, 1.0);
                let tilt = if engrave < 1.0 {
                    (engrave * std::f32::consts::PI * 2.0).sin() * 4.0
                } else {
                    0.0
                };
                OnboardVisual {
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
                    tag: Some(TagVisual {
                        name: if self.name_draft.is_empty() && !self.name_focused {
                            "点铭牌开始刻".to_string()
                        } else {
                            self.name_draft.clone()
                        },
                        engrave,
                        tilt,
                        erase: 1.0,
                        dimmed: !self.name_focused,
                        caret_on: self.name_focused && (self.act_ms / 530).is_multiple_of(2),
                    }),
                    call: None,
                }
            }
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

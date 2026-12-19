//! 运行时整窗渲染组装、窗口定位与常驻气泡动作按钮命中点击辅助。

use super::super::*;

/// 画一整窗：猫加上它此刻的话。没有字体就只画猫，窗口大小不变。
/// 每一帧都是整窗，所以说话与收话时窗口不改尺寸，猫也不会上下跳；`relayout` 报给内核的
/// 头部位置里带着气泡区的 96，只有整窗才对得上。
#[cfg(test)]
pub(in crate::runtime) fn render(app: &App, pose: &Pose) -> io::Result<Frame> {
    render_rig_scene(app, &whisker_core::rig::RigPose::from_pose(pose)).map(|s| s.frame)
}

fn to_bubble_kind(kind: whisker_core::behavior::SpeechKind) -> whisker_render::bubble::BubbleKind {
    match kind {
        whisker_core::behavior::SpeechKind::Passive => whisker_render::bubble::BubbleKind::Passive,
        whisker_core::behavior::SpeechKind::Interactive => {
            whisker_render::bubble::BubbleKind::Interactive
        }
        whisker_core::behavior::SpeechKind::AckRequired => {
            whisker_render::bubble::BubbleKind::AckRequired
        }
    }
}

/// 按连续骨骼姿态画一整窗：猫加上它此刻的话（仅返回帧像素）。
pub(in crate::runtime) fn render_rig(
    app: &App,
    rig: &whisker_core::rig::RigPose,
) -> io::Result<Frame> {
    render_rig_scene(app, rig).map(|s| s.frame)
}

/// 按连续骨骼姿态画一整窗（含三档发言气泡与动作按钮命中区）。
pub(in crate::runtime) fn render_rig_scene(
    app: &App,
    rig: &whisker_core::rig::RigPose,
) -> io::Result<scene::Scene> {
    let now = app.clock.mono();
    let speech = app.font.as_ref().and_then(|_| {
        app.world.speech_bubble(now).map(|(text, kind)| {
            let mut bubble = whisker_render::bubble::SpeechBubble::new(text, to_bubble_kind(kind));
            if kind == whisker_core::behavior::SpeechKind::AckRequired
                && app.active_reminder.is_some()
                && app.world.bubble_reminder_id(now).is_some()
            {
                bubble = bubble.with_snooze("稍后10分");
            }
            bubble
        })
    });
    let onboard = app.world.onboard_visual();
    let occluders: Vec<_> = app
        .world
        .window_occluders()
        .into_iter()
        .map(|occ| whisker_core::behavior::WindowOccluder {
            rect: Rect::new(
                occ.rect.x.saturating_sub(app.world.pos.x),
                occ.rect.y.saturating_sub(app.world.pos.y),
                occ.rect.w,
                occ.rect.h,
            ),
            style: occ.style,
        })
        .collect();
    let use_sprite = onboard.is_none()
        && !app.world.is_departing()
        && app.world.cover_phase() == whisker_core::gaze::CoverPhase::Off;
    let sprite = use_sprite
        .then(|| app.mods.sprite_pack())
        .flatten()
        .map(|pack| {
            let behavior_key = mods::behavior_key(app.world.behavior());
            scene::SpriteOverlay {
                pack,
                behavior_key,
                phase: pack.phase_at(behavior_key, app.clock.mono().0),
            }
        });
    let laser_vis = app.world.laser_visual_state();
    let laser = laser_overlay_from_world(&laser_vis, app.world.pos, app.scale);
    let ambient = ambient_overlay_from_world(&app.world, onboard.is_some(), laser.is_some(), now.0);
    scene::render_rig_with_overlays(
        rig,
        &app.look,
        speech,
        onboard.as_ref(),
        app.font.as_ref(),
        app.scale,
        &occluders,
        crate::settings::shadow_style_to_render(app.settings.shadow_style),
        sprite,
        laser,
        ambient,
    )
}

/// 实机氛围情绪粒子门控输入（便于离线单测完整覆盖各类静默条件与安全区边界）。
#[derive(Debug, Clone, Copy)]
struct AmbientGateInput {
    behavior: whisker_core::behavior::Behavior,
    joy: f32,
    onboarding: bool,
    departing: bool,
    privacy_cover: bool,
    do_not_disturb: bool,
    laser_active: bool,
    peek_box_active: bool,
    now_ms: u64,
}

/// 按当前世界状态与静默门控决定是否叠加氛围情绪粒子（开箱/离场/隐私遮罩/免打扰/激光/躲猫猫时静默关闭）。
fn ambient_overlay_from_world(
    world: &whisker_core::world::World,
    onboarding: bool,
    laser_active: bool,
    now_ms: u64,
) -> Option<scene::AmbientOverlay> {
    select_ambient_overlay(AmbientGateInput {
        behavior: world.behavior(),
        joy: world.affect().sanitized().joy,
        onboarding,
        departing: world.is_departing(),
        privacy_cover: world.cover_phase() != whisker_core::gaze::CoverPhase::Off,
        do_not_disturb: world.do_not_disturb(),
        laser_active: laser_active || world.laser_visual_state().active,
        peek_box_active: world.peek_box_active(),
        now_ms,
    })
}

fn select_ambient_overlay(input: AmbientGateInput) -> Option<scene::AmbientOverlay> {
    use whisker_core::behavior::Behavior;
    use whisker_render::cat::{AmbientFxStyle, AmbientKind};

    if input.onboarding
        || input.departing
        || input.privacy_cover
        || input.do_not_disturb
        || input.laser_active
        || input.peek_box_active
    {
        return None;
    }

    let joy = if input.joy.is_finite() {
        input.joy.clamp(0.0, 1.0)
    } else {
        0.0
    };

    if input.behavior == Behavior::Sleep {
        let phase = (input.now_ms % 3600) as f32 / 3600.0;
        let mut style =
            AmbientFxStyle::new(AmbientKind::SleepZzz, phase).with_anchor((148.0, 46.0));
        style.intensity = 0.85;
        return Some(scene::AmbientOverlay { style });
    }

    let happy_play = matches!(
        input.behavior,
        Behavior::Knead | Behavior::Nuzzle | Behavior::Greet
    ) || (joy >= 0.45
        && matches!(
            input.behavior,
            Behavior::Idle
                | Behavior::Watch
                | Behavior::ChaseCursor
                | Behavior::Pounce
                | Behavior::Stretch
        ));

    if happy_play {
        let phase = (input.now_ms % 2600) as f32 / 2600.0;
        let mut style =
            AmbientFxStyle::new(AmbientKind::HappyHearts, phase).with_anchor((148.0, 42.0));
        style.intensity = (0.68 + 0.28 * joy).clamp(0.68, 0.96);
        return Some(scene::AmbientOverlay { style });
    }

    None
}

/// 将 `World::laser_visual_state()` 的屏幕逻辑坐标换算为 `192×288` 整窗逻辑画布叠加参数。
/// 窗口原点为 `win_pos`（物理像素），按 `safe_scale(scale)` 转为逻辑坐标后相减，天然包含 `CAT_TOP` 区域偏移。
fn laser_overlay_from_world(
    vis: &whisker_core::world::LaserVisualState,
    win_pos: Point,
    scale: f32,
) -> Option<scene::LaserOverlay> {
    let s = whisker_core::geom::safe_scale(scale);
    let win_lx = win_pos.x as f32 / s;
    let win_ly = win_pos.y as f32 / s;
    let (w, h) = whisker_core::pose::SCENE_SIZE;
    let pad = 28.0;
    let in_view = |(x, y): (f32, f32)| {
        x.is_finite() && y.is_finite() && x >= -pad && x <= w + pad && y >= -pad && y <= h + pad
    };

    let dot = if vis.active {
        vis.dot.and_then(|(gx, gy)| {
            let pos = (gx - win_lx, gy - win_ly);
            let trail_from = vis
                .trail
                .iter()
                .find(|pt| pt.alpha > 0.05 && (pt.x - gx).hypot(pt.y - gy) >= 1.5)
                .map(|pt| (pt.x - win_lx, pt.y - win_ly));
            if !in_view(pos) && !trail_from.is_some_and(in_view) {
                return None;
            }
            let mut style = whisker_render::cat::LaserDotStyle::new(pos);
            if let Some(from) = trail_from {
                style = style.with_trail(from);
            }
            Some(style)
        })
    } else {
        None
    };

    let dust = vis.landing_dust.and_then(|d| {
        let center = (d.x - win_lx, d.y - win_ly);
        if !in_view(center) {
            return None;
        }
        let mut style = whisker_render::cat::PounceDustStyle::new(center, d.decay);
        style.intensity = d.impact.clamp(0.35, 1.0);
        Some(style)
    });

    if dot.is_none() && dust.is_none() {
        None
    } else {
        Some(scene::LaserOverlay { dot, dust })
    }
}

/// 开窗前的第一帧：默认姿态的猫站在整窗里，没有话，所以用不着字体。
/// 窗口按它的尺寸开，首帧上屏才不用改窗口大小。
pub(in crate::runtime) fn first_frame(look: &Look, scale: f32) -> io::Result<Frame> {
    scene::render(&Pose::default(), look, None, None, scale)
        .map(|scene| scene.frame)
        .map_err(|e| io::Error::other(format!("渲染失败：{e}")))
}

/// 开窗的位置是主屏上的窝：右下角往里留一点边。与换屏时搬窝用的是内核里同一个算法。
pub(in crate::runtime) fn default_pos(size: Point, primary: &Monitor) -> Point {
    whisker_core::behavior::home_nest(&primary.work, &Rect::new(0, 0, size.x, size.y))
}

/// 窗口落在这块屏幕上就用哪块显示器的下标。写死 0 会在副屏排前面时把窗口夹到别的屏。
pub(in crate::runtime) fn monitor_of(monitors: &[Monitor], pos: Point, size: Point) -> usize {
    let center = Rect::new(pos.x, pos.y, size.x, size.y).center();
    Monitor::index_containing(monitors, center).unwrap_or(0)
}

impl App {
    /// 光标是否命中当前帧气泡内的可点击动作按钮（如常驻提醒气泡的「知道了」按钮）。
    pub(super) fn bubble_action_at(
        &self,
        cursor: Point,
    ) -> Option<whisker_render::bubble::BubbleAction> {
        if self.bubble_actions.is_empty() {
            return None;
        }
        let scale = whisker_core::geom::safe_scale(self.scale);
        let lx = cursor.x.saturating_sub(self.world.pos.x) as f32 / scale;
        let ly = cursor.y.saturating_sub(self.world.pos.y) as f32 / scale;
        self.bubble_actions
            .iter()
            .find(|hit| hit.rect.contains(lx, ly))
            .map(|hit| hit.action)
    }

    /// 若窗口局部点击坐标命中常驻气泡动作按钮：命中「知道了」派发 `Event::BubbleAck`，
    /// 命中「稍后10分」则执行稍后 10 分钟提醒并记录日志，均清空当前命中区并返回 `true` 拦截拖拽。
    pub(in crate::runtime) fn try_ack_bubble_click(
        &mut self,
        x: i32,
        y: i32,
        events: &mut Vec<Event>,
    ) -> bool {
        const SNOOZE_MS: u64 = 10 * 60 * 1000;
        let screen_pos = Point::new(
            self.world.pos.x.saturating_add(x),
            self.world.pos.y.saturating_add(y),
        );
        match self.bubble_action_at(screen_pos) {
            Some(whisker_render::bubble::BubbleAction::Ack) => {
                self.bubble_actions.clear();
                events.push(Event::BubbleAck);
                true
            }
            Some(whisker_render::bubble::BubbleAction::Snooze) => {
                self.bubble_actions.clear();
                if self.snooze_active_reminder(SNOOZE_MS) {
                    self.logger
                        .info("reminder", "用户点击气泡按钮：稍后 10 分钟再提醒");
                }
                true
            }
            None => false,
        }
    }

    /// 光标是否压在猫身上可点像素或气泡动作按钮上（窗后遮挡矩形内一律视为穿透，气泡按钮优先）。
    pub(in crate::runtime) fn on_body(&self, cursor: Point) -> bool {
        if self.bubble_action_at(cursor).is_some() {
            return true;
        }
        if self
            .world
            .window_occluders()
            .iter()
            .any(|occ| occ.rect.contains(cursor))
        {
            return false;
        }
        self.frame.is_opaque_at(
            cursor.x.saturating_sub(self.world.pos.x),
            cursor.y.saturating_sub(self.world.pos.y),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::world::{LaserDustFx, LaserPhase, LaserTrailPoint, LaserVisualState};

    fn empty_laser() -> LaserVisualState {
        LaserVisualState {
            active: false,
            phase: LaserPhase::Inactive,
            dot: None,
            trail: Vec::new(),
            landing_dust: None,
            pounce_count: 0,
            hit_count: 0,
            miss_count: 0,
            stamina: 0.0,
            last_pounce_hit: None,
        }
    }

    #[test]
    fn laser_overlay_maps_dpi_and_cat_top_coordinates_and_culls_offscreen() {
        assert!(laser_overlay_from_world(&empty_laser(), Point::new(200, 100), 2.0).is_none());

        // 窗口物理原点 (200, 100) @ scale=2.0 -> 逻辑原点 (100, 50)
        // 屏幕逻辑点 (220, 50 + CAT_TOP + 60) -> 画布局部 (120, CAT_TOP + 60)
        let cat_y = 50.0 + whisker_core::pose::CAT_TOP + 60.0;
        let vis = LaserVisualState {
            active: true,
            phase: LaserPhase::Stalk,
            dot: Some((220.0, cat_y)),
            trail: vec![LaserTrailPoint {
                x: 190.0,
                y: cat_y + 12.0,
                alpha: 0.8,
            }],
            landing_dust: Some(LaserDustFx {
                x: 196.0,
                y: 50.0 + whisker_core::pose::CAT_TOP + 148.0,
                decay: 0.25,
                impact: 0.85,
                hit: true,
            }),
            ..empty_laser()
        };
        let ov = laser_overlay_from_world(&vis, Point::new(200, 100), 2.0).unwrap();
        let dot = ov.dot.unwrap();
        assert!((dot.pos.0 - 120.0).abs() < 1e-4);
        assert!((dot.pos.1 - (whisker_core::pose::CAT_TOP + 60.0)).abs() < 1e-4);
        assert_eq!(
            dot.trail_from,
            Some((90.0, whisker_core::pose::CAT_TOP + 72.0))
        );
        let dust = ov.dust.unwrap();
        assert!((dust.center.0 - 96.0).abs() < 1e-4);
        assert!((dust.center.1 - (whisker_core::pose::CAT_TOP + 148.0)).abs() < 1e-4);
        assert!((dust.progress - 0.25).abs() < 1e-4);

        // 远离窗口外的红点应被安全剔除
        let far = LaserVisualState {
            active: true,
            phase: LaserPhase::Stalk,
            dot: Some((999.0, 999.0)),
            ..empty_laser()
        };
        assert!(laser_overlay_from_world(&far, Point::new(200, 100), 2.0).is_none());
    }

    #[test]
    fn ambient_overlay_respects_silent_gates_and_safe_zone() {
        use whisker_core::behavior::Behavior;
        use whisker_render::cat::AmbientKind;

        let base = AmbientGateInput {
            behavior: Behavior::Sleep,
            joy: 0.0,
            onboarding: false,
            departing: false,
            privacy_cover: false,
            do_not_disturb: false,
            laser_active: false,
            peek_box_active: false,
            now_ms: 900,
        };

        // 睡眠态映射 SleepZzz，锚点位于猫画布安全区（y >= 24，绝不侵入气泡区）
        let sleep = select_ambient_overlay(base).unwrap();
        assert_eq!(sleep.style.kind, AmbientKind::SleepZzz);
        assert!(sleep.style.anchor.1 >= 24.0 && sleep.style.anchor.0 <= 164.0);

        // 踩奶与高喜悦玩耍映射 HappyHearts
        let knead = select_ambient_overlay(AmbientGateInput {
            behavior: Behavior::Knead,
            joy: 0.2,
            ..base
        })
        .unwrap();
        assert_eq!(knead.style.kind, AmbientKind::HappyHearts);
        assert!(knead.style.anchor.1 >= 24.0);

        let joyful_play = select_ambient_overlay(AmbientGateInput {
            behavior: Behavior::Idle,
            joy: 0.72,
            ..base
        })
        .unwrap();
        assert_eq!(joyful_play.style.kind, AmbientKind::HappyHearts);

        // 普通低喜悦待机静默关闭
        assert!(
            select_ambient_overlay(AmbientGateInput {
                behavior: Behavior::Idle,
                joy: 0.1,
                ..base
            })
            .is_none()
        );

        // 6 类静默门控（开箱/离场/隐私遮罩/免打扰/激光/躲猫猫）均强制关闭
        let silenced = [
            AmbientGateInput {
                onboarding: true,
                ..base
            },
            AmbientGateInput {
                departing: true,
                ..base
            },
            AmbientGateInput {
                privacy_cover: true,
                ..base
            },
            AmbientGateInput {
                do_not_disturb: true,
                ..base
            },
            AmbientGateInput {
                laser_active: true,
                ..base
            },
            AmbientGateInput {
                peek_box_active: true,
                ..base
            },
        ];
        for case in silenced {
            assert!(select_ambient_overlay(case).is_none());
        }
    }
}

//! 运行时整窗渲染组装、窗口定位与常驻气泡动作按钮命中点击辅助。

use whisker_core::{
    behavior::SpeechKind,
    event::WeatherKind,
    gaze::CoverPhase,
    geom::safe_scale,
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    stage_prop::{PropKind, PropPhase},
    world::{
        AmbientMoodKind, AmbientMoodState, LaserVisualState, WeatherVisualState, World,
        YarnVisualState,
    },
};
use whisker_render::{
    bubble::{BubbleAction, BubbleKind, SpeechBubble},
    cat::{
        AmbientFxStyle, AmbientKind, LaserDotStyle, PounceDustStyle, ScratchSparksStyle,
        SunbathGlowStyle, WeatherFxKind, WeatherFxStyle,
    },
    stage_prop::RollingYarnStyle,
};

use super::super::*;

/// 画一整窗：猫加上它此刻的话。没有字体就只画猫，窗口大小不变。
#[cfg(test)]
pub(in crate::runtime) fn render(app: &App, pose: &Pose) -> io::Result<Frame> {
    render_rig_scene(app, &RigPose::from_pose(pose)).map(|s| s.frame)
}

fn to_bubble_kind(kind: SpeechKind) -> BubbleKind {
    match kind {
        SpeechKind::Passive => BubbleKind::Passive,
        SpeechKind::Interactive => BubbleKind::Interactive,
        SpeechKind::AckRequired => BubbleKind::AckRequired,
    }
}

/// 按连续骨骼姿态画一整窗：猫加上它此刻的话（仅返回帧像素）。
pub(in crate::runtime) fn render_rig(app: &App, rig: &RigPose) -> io::Result<Frame> {
    render_rig_scene(app, rig).map(|s| s.frame)
}

/// 按连续骨骼姿态画一整窗（含三档发言气泡与动作按钮命中区）。
pub(in crate::runtime) fn render_rig_scene(app: &App, rig: &RigPose) -> io::Result<scene::Scene> {
    let now = app.clock.mono();
    let speech = app.font.as_ref().and_then(|_| {
        app.world.speech_bubble(now).map(|(text, kind)| {
            let mut bubble = SpeechBubble::new(text, to_bubble_kind(kind));
            if kind == SpeechKind::AckRequired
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
        && app.world.cover_phase() == CoverPhase::Off;
    let sprite = use_sprite
        .then(|| app.mods.sprite_pack())
        .flatten()
        .map(|pack| {
            let behavior_key = mods::behavior_key(app.world.behavior());
            scene::SpriteOverlay {
                pack,
                behavior_key,
                phase: pack.phase_at(behavior_key, now.0),
            }
        });
    let laser = laser_overlay_from_world(&app.world.laser_visual_state(), app.world.pos, app.scale);
    let ambient = ambient_overlay_from_world(&app.world, now);
    let yarn = app
        .world
        .yarn_visual_state()
        .and_then(|vis| yarn_overlay_from_world(&vis, app.world.pos, app.scale));
    let weather = weather_overlay_from_world(&app.world, now);
    let activity = activity_overlay_from_world(&app.world, rig, now);
    scene::render_rig_with_all_overlays(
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
        yarn,
        weather,
        activity,
    )
}

/// 将 `World::yarn_visual_state()` 的工作区逻辑坐标换算为 `192×288` 整窗逻辑画布的前景毛线球叠加参数。
fn yarn_overlay_from_world(
    vis: &YarnVisualState,
    win_pos: Point,
    scale: f32,
) -> Option<scene::YarnOverlay> {
    if !vis.active || !vis.x.is_finite() || !vis.y.is_finite() {
        return None;
    }
    let s = safe_scale(scale);
    let (lx, ly) = (vis.x - win_pos.x as f32 / s, vis.y - win_pos.y as f32 / s);
    let ((w, h), pad) = (SCENE_SIZE, 48.0);
    if lx < -pad || lx > w + pad || ly < CAT_TOP - 12.0 || ly > h + pad {
        return None;
    }
    let style = RollingYarnStyle::new((lx, ly), vis.spin_rad)
        .with_velocity(vis.normalized_vx())
        .with_bounce(vis.bounce_squash, vis.bounce_height);
    Some(scene::YarnOverlay { style })
}

/// 直接消费内核 `World::ambient_mood_state(now)`，将全天候 4 种氛围状态映射为场景安全区粒子叠加参数。
fn ambient_overlay_from_world(world: &World, now: MonoMs) -> Option<scene::AmbientOverlay> {
    world
        .ambient_mood_state(now)
        .and_then(ambient_overlay_from_state)
}

/// 将内核只读 `AmbientMoodState` 换算为渲染层 `AmbientOverlay`（含全量有限值守卫与安全区锚点）。
fn ambient_overlay_from_state(state: AmbientMoodState) -> Option<scene::AmbientOverlay> {
    if !state.intensity.is_finite() || !state.phase_sec.is_finite() {
        return None;
    }
    let intensity = state.intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return None;
    }
    let (kind, period_sec, anchor) = match state.kind {
        AmbientMoodKind::SleepZzz => (AmbientKind::SleepZzz, 3.6, (148.0, 46.0)),
        AmbientMoodKind::HappyHearts => (AmbientKind::HappyHearts, 2.6, (148.0, 42.0)),
        AmbientMoodKind::NightMoon => (AmbientKind::NightMoon, 5.2, (150.0, 38.0)),
        AmbientMoodKind::MorningGlow => (AmbientKind::MorningGlow, 4.4, (146.0, 44.0)),
    };
    let phase = (state.phase_sec / period_sec).rem_euclid(1.0);
    let mut style = AmbientFxStyle::new(kind, phase).with_anchor(anchor);
    style.intensity = intensity;
    Some(scene::AmbientOverlay { style })
}

/// 直接消费内核 `World::weather_visual_state(now)`，将桌面微天气映射为场景安全区叠层参数。
fn weather_overlay_from_world(world: &World, now: MonoMs) -> Option<scene::WeatherOverlay> {
    world
        .weather_visual_state(now)
        .and_then(weather_overlay_from_state)
}

/// 将内核只读 `WeatherVisualState` 换算为渲染层 `WeatherOverlay`（含全量有限值与晴天静默守卫）。
fn weather_overlay_from_state(state: WeatherVisualState) -> Option<scene::WeatherOverlay> {
    if !state.intensity.is_finite() || !state.phase_secs.is_finite() {
        return None;
    }
    let intensity = state.intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return None;
    }
    let (kind, period_sec) = match state.kind {
        WeatherKind::Clear => return None,
        WeatherKind::Sunbeam => (WeatherFxKind::Sunbeam, 5.6),
        WeatherKind::Rain => (WeatherFxKind::Rain, 1.4),
        WeatherKind::Snow => (WeatherFxKind::Snow, 4.8),
        WeatherKind::Leaves => (WeatherFxKind::Leaves, 4.2),
    };
    let phase = (state.phase_secs / period_sec).rem_euclid(1.0);
    Some(scene::WeatherOverlay {
        style: WeatherFxStyle::new(kind, phase).with_intensity(intensity),
    })
}

/// 消费 `World::sunbath_active/intensity` 与猫抓板解压/道具状态，组装场景环境互动微特效。
fn activity_overlay_from_world(
    world: &World,
    rig: &RigPose,
    now: MonoMs,
) -> Option<scene::ActivityOverlay> {
    let sunbath = world
        .sunbath_active()
        .then(|| sunbath_overlay_from_intensity(world.sunbath_intensity(), now))
        .flatten();
    let scratch = scratch_overlay_from_world(world, rig, now);
    (sunbath.is_some() || scratch.is_some()).then_some(scene::ActivityOverlay { sunbath, scratch })
}

/// 将只读晒太阳强度映射为克制通透的暖金光斑样式（含非有限值与极弱值守卫）。
fn sunbath_overlay_from_intensity(raw_intensity: f32, now: MonoMs) -> Option<SunbathGlowStyle> {
    if !raw_intensity.is_finite() {
        return None;
    }
    let intensity = raw_intensity.clamp(0.0, 1.0);
    if intensity <= 0.005 {
        return None;
    }
    let phase = ((now.0 as f32 / 1000.0) / 5.4).rem_euclid(1.0);
    Some(SunbathGlowStyle::new(phase).with_intensity(intensity * 0.88))
}

/// 根据猫抓板解压状态或 `PropKind::ScratchPost` 活跃进度生成双爪木屑与动线特效。
fn scratch_overlay_from_world(
    world: &World,
    rig: &RigPose,
    now: MonoMs,
) -> Option<ScratchSparksStyle> {
    if world.do_not_disturb() || world.cover_phase() != CoverPhase::Off {
        return None;
    }
    let prop_progress = rig
        .effective_stage_prop()
        .and_then(|p| match (p.kind, p.phase) {
            (PropKind::ScratchPost, PropPhase::Active(progress)) if progress.is_finite() => {
                Some((progress * 3.5).rem_euclid(1.0))
            }
            _ => None,
        });
    let phase = prop_progress.or_else(|| {
        world
            .scratch_break_active()
            .then(|| ((now.0 as f32 / 1000.0) / 0.65).rem_euclid(1.0))
    })?;
    let mut style = ScratchSparksStyle::new(phase).with_intensity(0.86);
    if rig.facing_scale < 0.0 {
        style.origin_pt.0 = 50.0;
    }
    Some(style)
}

/// 将 `World::laser_visual_state()` 的屏幕逻辑坐标换算为 `192×288` 整窗逻辑画布叠加参数。
fn laser_overlay_from_world(
    vis: &LaserVisualState,
    win_pos: Point,
    scale: f32,
) -> Option<scene::LaserOverlay> {
    let s = safe_scale(scale);
    let (win_lx, win_ly) = (win_pos.x as f32 / s, win_pos.y as f32 / s);
    let ((w, h), pad) = (SCENE_SIZE, 28.0);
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
            let mut style = LaserDotStyle::new(pos);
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
        let mut style = PounceDustStyle::new(center, d.decay);
        style.intensity = d.impact.clamp(0.35, 1.0);
        Some(style)
    });

    (dot.is_some() || dust.is_some()).then_some(scene::LaserOverlay { dot, dust })
}

/// 开窗前的第一帧：默认姿态的猫站在整窗里，没有话，所以用不着字体。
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
    pub(super) fn bubble_action_at(&self, cursor: Point) -> Option<BubbleAction> {
        if self.bubble_actions.is_empty() {
            return None;
        }
        let scale = safe_scale(self.scale);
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
            Some(BubbleAction::Ack) => {
                self.bubble_actions.clear();
                events.push(Event::BubbleAck);
                true
            }
            Some(BubbleAction::Snooze) => {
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
    use whisker_core::stage_prop::sample_interactive_prop;
    use whisker_core::world::{LaserDustFx, LaserPhase, LaserTrailPoint};

    fn test_world(seed: u64) -> World {
        World::new(
            Point::new(0, 0),
            Point::new(192, 288),
            Rect::new(0, 0, 1280, 800),
            seed,
        )
    }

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
        let cat_y = 50.0 + CAT_TOP + 60.0;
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
                y: 50.0 + CAT_TOP + 148.0,
                decay: 0.25,
                impact: 0.85,
                hit: true,
            }),
            ..empty_laser()
        };
        let ov = laser_overlay_from_world(&vis, Point::new(200, 100), 2.0).unwrap();
        let dot = ov.dot.unwrap();
        assert!((dot.pos.0 - 120.0).abs() < 1e-4 && (dot.pos.1 - (CAT_TOP + 60.0)).abs() < 1e-4);
        assert_eq!(dot.trail_from, Some((90.0, CAT_TOP + 72.0)));
        let dust = ov.dust.unwrap();
        assert!(
            (dust.center.0 - 96.0).abs() < 1e-4 && (dust.center.1 - (CAT_TOP + 148.0)).abs() < 1e-4
        );
        assert!((dust.progress - 0.25).abs() < 1e-4);
        let far = LaserVisualState {
            active: true,
            phase: LaserPhase::Stalk,
            dot: Some((999.0, 999.0)),
            ..empty_laser()
        };
        assert!(laser_overlay_from_world(&far, Point::new(200, 100), 2.0).is_none());
    }

    #[test]
    fn ambient_overlay_maps_all_four_core_kinds_and_guards_invalid_states() {
        for (kind, render_kind, intensity) in [
            (AmbientMoodKind::SleepZzz, AmbientKind::SleepZzz, 0.85),
            (AmbientMoodKind::HappyHearts, AmbientKind::HappyHearts, 0.90),
            (AmbientMoodKind::NightMoon, AmbientKind::NightMoon, 0.42),
            (AmbientMoodKind::MorningGlow, AmbientKind::MorningGlow, 0.50),
        ] {
            let s = AmbientMoodState {
                kind,
                intensity,
                phase_sec: 1.8,
            };
            let ov = ambient_overlay_from_state(s).unwrap();
            assert_eq!(ov.style.kind, render_kind);
            assert!((ov.style.intensity - intensity).abs() < 1e-5 && ov.style.anchor.1 >= 24.0);
        }
        for (kind, intensity, phase_sec) in [
            (AmbientMoodKind::NightMoon, f32::NAN, 1.0),
            (AmbientMoodKind::MorningGlow, 0.0, 1.0),
            (AmbientMoodKind::SleepZzz, 0.8, f32::INFINITY),
        ] {
            let bad = AmbientMoodState {
                kind,
                intensity,
                phase_sec,
            };
            assert!(ambient_overlay_from_state(bad).is_none());
        }
        let mut world = test_world(7);
        world.apply_affect_impulse(whisker_core::affect::AffectChannel::Joy, 0.8);
        let happy = ambient_overlay_from_world(&world, MonoMs(1_500)).unwrap();
        assert_eq!(happy.style.kind, AmbientKind::HappyHearts);
        world.set_do_not_disturb(true);
        assert!(ambient_overlay_from_world(&world, MonoMs(1_600)).is_none());
    }

    #[test]
    fn yarn_overlay_maps_dpi_coordinates_and_culls_offscreen() {
        let base = YarnVisualState {
            x: 240.0,
            y: 50.0 + CAT_TOP + 135.0,
            vx: 320.0,
            spin_rad: 1.5,
            bounce_height: 4.0,
            bounce_squash: 0.3,
            active: true,
            bat_count: 1,
            bounce_count: 0,
        };
        let ov = yarn_overlay_from_world(&base, Point::new(200, 100), 2.0).unwrap();
        assert!(
            (ov.style.center.0 - 140.0).abs() < 1e-4 && (ov.style.velocity_x - 0.5).abs() < 1e-4
        );
        assert!(
            (ov.style.center.1 - (CAT_TOP + 135.0)).abs() < 1e-4
                && (ov.style.height_above_ground - 4.0).abs() < 1e-4
        );
        for culled in [
            YarnVisualState {
                active: false,
                ..base
            },
            YarnVisualState { x: 999.0, ..base },
            YarnVisualState {
                y: 50.0 + 20.0,
                ..base
            },
        ] {
            assert!(yarn_overlay_from_world(&culled, Point::new(200, 100), 2.0).is_none());
        }
    }

    #[test]
    fn weather_overlay_maps_all_four_kinds_and_respects_silent_gates() {
        for (kind, fx_kind) in [
            (WeatherKind::Sunbeam, WeatherFxKind::Sunbeam),
            (WeatherKind::Rain, WeatherFxKind::Rain),
            (WeatherKind::Snow, WeatherFxKind::Snow),
            (WeatherKind::Leaves, WeatherFxKind::Leaves),
        ] {
            let s = WeatherVisualState {
                kind,
                intensity: 0.72,
                phase_secs: 2.3,
            };
            let ov = weather_overlay_from_state(s).unwrap();
            assert_eq!(ov.style.kind, fx_kind);
            assert!(
                (ov.style.intensity - 0.72).abs() < 1e-5 && (0.0..1.0).contains(&ov.style.phase)
            );
        }
        for (kind, intensity, phase_secs) in [
            (WeatherKind::Clear, 1.0, 1.0),
            (WeatherKind::Rain, f32::NAN, 1.0),
            (WeatherKind::Snow, 0.0, 1.0),
            (WeatherKind::Leaves, 0.8, f32::INFINITY),
        ] {
            let bad = WeatherVisualState {
                kind,
                intensity,
                phase_secs,
            };
            assert!(weather_overlay_from_state(bad).is_none());
        }
        let mut world = test_world(9);
        assert!(weather_overlay_from_world(&world, MonoMs(1_000)).is_none());
        world.handle(Event::Weather(WeatherKind::Rain));
        let rain = weather_overlay_from_world(&world, MonoMs(1_500)).unwrap();
        assert_eq!(rain.style.kind, WeatherFxKind::Rain);
        world.set_do_not_disturb(true);
        assert!(weather_overlay_from_world(&world, MonoMs(1_600)).is_none());
        world.set_do_not_disturb(false);
        world.handle(Event::Weather(WeatherKind::Clear));
        assert!(weather_overlay_from_world(&world, MonoMs(1_700)).is_none());
    }

    #[test]
    fn activity_overlay_maps_sunbath_and_scratch_and_guards_dnd_and_invalid() {
        for bad in [f32::NAN, f32::INFINITY, 0.0, -0.5] {
            assert!(sunbath_overlay_from_intensity(bad, MonoMs(1_000)).is_none());
        }
        let idle_rig = RigPose::from_pose(&Pose::default());
        let mut world = test_world(11);
        assert!(activity_overlay_from_world(&world, &idle_rig, MonoMs(1_000)).is_none());

        world.handle(Event::Sunbath);
        let sun = activity_overlay_from_world(&world, &idle_rig, MonoMs(1_200)).unwrap();
        assert!(
            sun.sunbath
                .is_some_and(|s| s.intensity > 0.1 && s.intensity <= 0.88)
        );
        world.set_do_not_disturb(true);
        assert!(activity_overlay_from_world(&world, &idle_rig, MonoMs(1_300)).is_none());
        world.set_do_not_disturb(false);
        world.handle(Event::StopEnvAct);

        let (mut scratch_pose, _) = sample_interactive_prop(PropKind::ScratchPost, 0.45);
        scratch_pose.flip = true;
        let scratch_rig = RigPose::from_pose(&scratch_pose);
        let sp = activity_overlay_from_world(&world, &scratch_rig, MonoMs(1_500)).unwrap();
        assert_eq!(sp.scratch.unwrap().origin_pt.0, 50.0);
        world.set_do_not_disturb(true);
        assert!(activity_overlay_from_world(&world, &scratch_rig, MonoMs(1_600)).is_none());
    }
}

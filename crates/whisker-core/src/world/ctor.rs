//! `World` 实例构造、互动反馈与顶层事件入口分发（`new` / `react` / `handle`）。

use super::*;

impl World {
    /// `seed` 决定这个实例的动画节奏与性格。
    pub fn new(pos: Point, size: Point, work: Rect, seed: u64) -> World {
        let size = Point::new(size.x.max(1), size.y.max(1));
        let mut world = World {
            pos,
            size,
            work,
            areas: vec![work],
            seed,
            home_area: work,
            anim: Anim::new(seed),
            gaze: Gaze::new(seed),
            cover: EyeCover::new(),
            last_tick: MonoMs(0),
            last_tick_at: None,
            last_mono: None,
            head_offset: Point::new(size.x / 2, size.y / 3),
            cursor: None,
            on_body: false,
            click_through: false,
            quit: false,
            perception: Perception::new(),
            signals: Vec::new(),
            seen: 0,
            last_now: None,
            behavior: BehaviorState::new(pos, seed ^ 0x9E37_79B9_7F4A_7C15),
            stats: Stats::default(),
            personality: crate::stats::Personality::from_seed(seed),
            age_months: crate::stats::age_from_seed(seed),
            breed: crate::stats::Breed::from_seed(seed),
            sex: crate::stats::Sex::from_seed(seed),
            metabolic_state: crate::stats::MetabolicState::Intact,
            taste_profile: crate::stats::TasteProfile::from_seed(seed),
            affect: crate::affect::Affect::default(),
            rig_blender: crate::rig::RigBlender::new(),
            current_rig: None,
            prev_pos: pos,
            win_vel: [0.0, 0.0],
            win_accel: [0.0, 0.0],
            landing_fx_ms: None,
            landing_impact: 0.0,
            landing_fx_surface: LandingSurface::Ground,
            collar: crate::pose::Collar::FishTag,
            last_observe: None,
            mind: Mind::new(),
            scale: 1.0,
            peers: Vec::new(),
            explicit_look: None,
            onboard: None,
            depart: None,
            stage_prop: StagePropState::new(),
            terrain: TerrainMap::new(0, work, Rect::new(pos.x, pos.y, size.x, size.y), 1.0),
            support: None,
            support_rect: None,
            support_lost: None,
            window_terrain: true,
            do_not_disturb: false,
            dnd_anchor: None,
            dnd_anchor_pending: false,
            gaze_mode: GazeMode::default(),
            terrain_recheck: false,
            platform_sway: 0.0,
            sound_gate: SoundGate::new(),
            debug: DebugOverrides::default(),
            pomodoro: crate::pomodoro::Pomodoro::new(),
            laser: laser::LaserState::new(),
            peek_box: peek_box::PeekBoxState::new(),
            treat: treat::TreatState::new(),
            yarn: yarn_ball::YarnBallState::new(),
            petting: petting::PettingState::new(),
            weather: weather::WeatherState::new(),
            env_act: sunbath_scratch::EnvActState::new(),
            milestones: milestones::MilestoneCounters::new(),
            pawprints: pawprints::PawprintsState::new(),
            nest: nest::NestState::new(),
            peer_skit: peer_skit::PeerSkitState::new(),
            pedometer: pedometer::PedometerState::new(),
            quick_timer: quick_timer::QuickTimerState::new(),
            wind_down: wind_down::WindDownState::new(),
            idle_theater: idle_theater::IdleTheaterState::new(),
            ritual_cue: ritual_cue::RitualCueState::new(),
            water_bowl: water_bowl::WaterBowlState::new(),
            breathing: breathing::BreathingState::new(),
            plant: plant::PlantState::new(),
            milestone_eggs: milestone_easter_egg::MilestoneEggState::new(),
            hand_play: engagement::HandPlayState::new(seed),
            emergence: emergence::EmergenceState::new(seed),
            self_care: bio_lifecycle::SelfCareState::new(),
            bio_tuning: crate::stats::BioTuning::default(),
            stomach: crate::stats::StomachState::new(0.25, 0.0, 0.0),
            metabolic: crate::stats::MetabolicTracker::default(),
            social_battery: crate::stats::SocialBattery::default(),
            trust: crate::stats::bonding::TrustState::new(),
            play_habits: crate::stats::habits::PlayHabits::new(),
            circadian: crate::stats::circadian::CircadianTracker::new(),
            bio_phase2: bio_phase2::BioPhase2Runtime::new(),
            metabolic_last_steps: 0,
            feed_refusal_count: 0,
            treat_satiation_events: 0,
            social_fatigue_count: 0,
        };
        world.pos = world.clamped(pos);
        world.prev_pos = world.pos;
        world.home_area = world.area();
        let area_idx = pick_area_idx(&world.areas, world.rect());
        world.terrain = TerrainMap::new(area_idx, world.home_area, world.rect(), world.scale);
        if world.pos.y >= floor_y(&world.home_area, &world.rect()) {
            world.support = Some(world.terrain.work_floor().id);
        }
        world
    }

    /// 主人做了动作之后猫说一句开心话，同时给主动布娃娃骨架一个轻柔的受抚弹动冲量。
    /// 调用方须先经 `apply_bio_action` 完成生理与情绪结算，避免重复加分。
    pub(super) fn react(&mut self, action: Action) -> Effect {
        self.rig_blender.apply_impulse(0.0, 110.0, 8.0);
        Effect::Speak {
            text: String::new(),
            ms: 3000,
            reason: crate::mind::Reason::Petted { action },
        }
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { now } => self.tick(now),
            Event::Cursor { pos, on_body } => {
                self.cursor = Some(pos);
                self.on_body = on_body;
                self.note_petting_cursor(pos, on_body);
                self.note_hand_play_cursor(pos);
                self.sync_facing();
                self.sync_click_through()
            }
            other => self.handle_other(other),
        }
    }
}

//! World：内核状态机的单元测试。
use super::*;

#[cfg(test)]
mod cases {
    use super::*;
    use crate::stats::{Delta, Stat};

    fn world() -> World {
        World::new(
            Point::new(100, 100),
            Point::new(192, 192),
            Rect::new(0, 0, 1920, 1040),
            1,
        )
    }

    #[test]
    fn unknown_cursor_keeps_window_clickable() {
        // 还不知道光标在哪，先保持可点，避免猫点不动。
        let mut w = world();
        let fx = w.handle(Event::Tick { now: MonoMs(0) });
        assert_eq!(fx, vec![Effect::Present]);
        assert!(!w.click_through);
    }

    #[test]
    fn click_through_follows_cursor() {
        let mut w = world();
        // 光标在透明处，穿透打开。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(110, 110),
            on_body: false,
        });
        assert_eq!(fx, vec![Effect::SetClickThrough { on: true }]);
        // 光标压在身上，穿透关闭。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(200, 160),
            on_body: true,
        });
        assert_eq!(fx, vec![Effect::SetClickThrough { on: false }]);
        // 状态没变就不重复发。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(201, 160),
            on_body: true,
        });
        assert!(fx.is_empty());
    }

    #[test]
    fn drag_moves_window_and_clamps_to_work() {
        let mut w = world();
        w.handle(Event::Cursor {
            pos: Point::new(200, 160),
            on_body: true,
        });
        let fx = w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        assert_eq!(fx[0], Effect::CaptureMouse { on: true });
        // 拖动期间就算光标报在透明处也保持可点。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(90, 90),
            on_body: false,
        });
        assert!(fx.is_empty());
        w.handle(Event::DragDelta { dx: 100, dy: -500 });
        assert_eq!(w.pos, Point::new(200, 0));
        w.handle(Event::DragDelta { dx: 5000, dy: 5000 });
        assert_eq!(w.pos, Point::new(1920 - 192, 1040 - 192));
        let fx = w.handle(Event::DragEnd);
        assert_eq!(fx, vec![Effect::CaptureMouse { on: false }]);
        // 松手后带着新位置轮询，光标在透明处，穿透恢复。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(5, 5),
            on_body: false,
        });
        assert_eq!(fx, vec![Effect::SetClickThrough { on: true }]);
    }

    #[test]
    fn unheld_drag_delta_is_ignored() {
        let mut w = world();
        assert!(w.handle(Event::DragDelta { dx: 50, dy: 50 }).is_empty());
        assert_eq!(w.pos, Point::new(100, 100));
        assert!(w.handle(Event::DragEnd).is_empty());
    }

    #[test]
    fn drag_start_keeps_click_through_state_in_step() {
        let mut w = world();
        w.handle(Event::Cursor {
            pos: Point::new(5, 5),
            on_body: false,
        });
        assert!(w.click_through());
        w.handle(Event::DragStart {
            pos: Point::new(5, 5),
        });
        // 拖动中光标报在透明处，不该再发一次穿透效果。
        assert!(
            w.handle(Event::Cursor {
                pos: Point::new(5, 5),
                on_body: false
            })
            .is_empty()
        );
        assert_eq!(
            w.handle(Event::Tick { now: MonoMs(1) }),
            vec![Effect::Present]
        );
        assert!(!w.click_through());
    }

    #[test]
    fn drag_delta_does_not_overflow() {
        let mut w = world();
        w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        w.handle(Event::DragDelta {
            dx: i32::MAX,
            dy: i32::MIN,
        });
        assert_eq!(w.pos, Point::new(1920 - 192, 0));
    }

    #[test]
    fn tick_waits_for_the_frame_interval() {
        let mut w = world();
        assert!(w.tick_due(None, MonoMs(0)));
        assert!(!w.tick_due(Some(MonoMs(10)), MonoMs(92)));
        assert!(w.tick_due(Some(MonoMs(10)), MonoMs(93)));
        // 眨眼期间帧间隔缩到 33。
        let mut now = 0;
        while !w.anim.is_blinking() {
            w.handle(Event::Tick { now: MonoMs(now) });
            now += 100;
        }
        assert!(!w.tick_due(Some(MonoMs(now)), MonoMs(now + 32)));
        assert!(w.tick_due(Some(MonoMs(now)), MonoMs(now + 33)));
    }

    #[test]
    fn head_center_follows_facing() {
        let mut w = world();
        w.handle(Event::Layout {
            size: Point::new(192, 192),
            work: Rect::new(0, 0, 1920, 1040),
            head_offset: Point::new(129, 69),
            scale: 1.0,
        });
        assert_eq!(w.head_center(), Point::new(229, 169));
        // 光标远在左边，猫转身朝左，头镜像到窗口的另一侧。
        w.handle(Event::Cursor {
            pos: Point::new(-500, 132),
            on_body: false,
        });
        assert_eq!(w.head_center(), Point::new(163, 169));
        // 光标落在画出来的头右边 60 像素：以画出来的头为基准，该转回朝右。
        w.handle(Event::Cursor {
            pos: Point::new(163 + 60, 169),
            on_body: false,
        });
        assert_eq!(w.head_center(), Point::new(229, 169));
    }

    #[test]
    fn tick_presents_and_wake_is_bounded() {
        let mut w = world();
        let fx = w.handle(Event::Tick { now: MonoMs(0) });
        assert_eq!(fx, vec![Effect::Present]);
        // 光标不在附近时，帧间隔 83 与轮询 80 取更早的 80。
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(0)), 80);
        w.handle(Event::Cursor {
            pos: Point::new(150, 150),
            on_body: false,
        });
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(0)), 16);
        // 快到帧点了就只睡到帧点，过了帧点立刻醒，不会退化成每毫秒醒一次。
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(70)), 13);
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(83)), 1);
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(90)), 1);
    }

    #[test]
    fn idle_cat_turns_to_the_cursor_and_a_walking_cat_keeps_its_heading() {
        let mut w = world();
        w.handle(Event::Layout {
            size: Point::new(192, 192),
            work: Rect::new(0, 0, 1920, 1040),
            head_offset: Point::new(129, 69),
            scale: 1.0,
        });
        // 光标远在左边：发呆的猫跟着转身，画出来的朝向与 head_center 是同一个。
        w.handle(Event::Cursor {
            pos: Point::new(-500, 132),
            on_body: false,
        });
        assert!(w.pose(MonoMs(0)).flip, "发呆时该跟着光标转身");
        assert_eq!(w.head_center(), Point::new(100 + 192 - 129, 100 + 69));
        // 犯困回窝，窝在左边。走动的朝向归行为层，光标跑到右边也不转身。
        w.behavior.nest = Point::new(0, 0);
        w.stats.apply_deltas(&[Delta {
            stat: Stat::Fatigue,
            amount: 80.0,
        }]);
        w.handle(Event::Observe {
            now: UnixMs(1000),
            mono: MonoMs(1000),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert_eq!(w.behavior(), Behavior::Walk);
        w.handle(Event::Cursor {
            pos: Point::new(5000, 132),
            on_body: false,
        });
        assert!(w.pose(MonoMs(1000)).flip, "走动时不跟光标转身");
        assert!(w.anim.facing_left());
        assert_eq!(w.head_center().x, w.pos.x + 192 - 129);
        // 走进窝里睡下，保持着走进来的方向，光标在右边也不翻身。
        // 头一拍心思说了句早上好，话挂在头上的时候猫不睡，要等它说完。
        let mut mono = 1000;
        while w.behavior() != Behavior::Sleep && mono < 20_000 {
            mono += 83;
            w.handle(Event::Observe {
                now: UnixMs(mono),
                mono: MonoMs(mono),
                idle_ms: 0,
                offset_secs: 8 * 3600,
            });
        }
        assert_eq!(w.behavior(), Behavior::Sleep);
        assert!(w.pose(MonoMs(mono)).flip, "睡着了不跟光标翻身");
        assert!(w.anim.facing_left());
    }

    #[test]
    fn a_dragged_cat_does_not_walk_out_of_your_hand() {
        let mut w = world();
        w.behavior.nest = Point::new(1500, 0);
        w.stats.apply_deltas(&[Delta {
            stat: Stat::Fatigue,
            amount: 80.0,
        }]);
        // 第一拍起意回窝，还没有位移。
        w.handle(Event::Observe {
            now: UnixMs(0),
            mono: MonoMs(0),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert_eq!(w.behavior(), Behavior::Walk);
        w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        w.handle(Event::DragDelta { dx: -50, dy: 200 });
        let held = w.pos;
        let fx = w.handle(Event::Observe {
            now: UnixMs(100),
            mono: MonoMs(100),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert_eq!(w.pos, held, "被拖着时行为层不该挪窗口");
        assert!(!fx.iter().any(|e| matches!(e, Effect::MoveWindow { .. })));
        // 松手后从新的位置接着走。
        w.handle(Event::DragEnd);
        let fx = w.handle(Event::Observe {
            now: UnixMs(200),
            mono: MonoMs(200),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        assert!(
            fx.iter().any(|e| matches!(e, Effect::MoveWindow { .. })),
            "{fx:?}"
        );
    }

    #[test]
    fn menu_quit_and_layout() {
        let mut w = world();
        let fx = w.handle(Event::Menu { item: MENU_QUIT });
        assert!(matches!(fx[1], Effect::Quit { code: 0 }));
        assert!(w.is_done());
        let mut w = world();
        w.handle(Event::Layout {
            size: Point::new(384, 384),
            work: Rect::new(0, 0, 300, 300),
            head_offset: Point::new(192, 96),
            scale: 1.0,
        });
        // 工作区比窗口小，贴左上角。
        assert_eq!(w.pos, Point::new(0, 0));
        assert_eq!(w.head_center(), Point::new(192, 96));
    }
}

#[cfg(test)]
mod perceive_tests {
    use super::*;
    use crate::{apps::Category, perceive::Lifecycle, time::UnixMs};

    struct Fixture;

    impl Fixture {
        fn world() -> World {
            World::new(
                Point::new(100, 100),
                Point::new(192, 192),
                Rect::new(0, 0, 1920, 1040),
                1,
            )
        }

        fn focus(w: &mut World, exe: &str, category: Category, ms: u64) -> Vec<Effect> {
            w.handle(Event::Focus {
                exe: exe.into(),
                title: String::new(),
                category,
                pid: 1,
                now: UnixMs(ms),
            })
        }

        fn observe(w: &mut World, ms: u64, idle_ms: u64) -> Vec<Effect> {
            w.handle(Event::Observe {
                now: UnixMs(ms),
                mono: MonoMs(ms),
                idle_ms,
                offset_secs: 8 * 3600,
            })
        }
    }

    #[test]
    fn focus_spans_become_usage_effects() {
        let mut w = Fixture::world();
        Fixture::focus(&mut w, "VS Code", Category::Work, 0);
        Fixture::observe(&mut w, 603_000, 0);
        assert!(w.take_usage_nothing());
        Fixture::focus(&mut w, "Chrome", Category::Media, 600_000);
        let effects = Fixture::observe(&mut w, 606_000, 0);
        let spans: Vec<_> = effects
            .iter()
            .filter_map(|e| match e {
                Effect::RecordUsage(span) => Some(span.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].app, "VS Code");
        assert_eq!(spans[0].duration_ms(), 600_000);
        assert_eq!(w.perception().focus.as_ref().unwrap().app, "Chrome");
    }

    #[test]
    fn lock_and_unlock_produce_signals() {
        let mut w = Fixture::world();
        w.handle(Event::Lifecycle {
            what: Lifecycle::Lock,
            now: UnixMs(1_000),
        });
        assert_eq!(w.perception().presence, crate::perceive::Presence::Locked);
        // 信号先留给心思，下一拍现状事件它看过之后运行时才取得到。
        assert!(w.take_signals().is_empty(), "心思还没看过，不交给运行时");
        Fixture::observe(&mut w, 1_083, 0);
        let signals = w.take_signals();
        assert!(
            signals
                .iter()
                .any(|s| matches!(s, Signal::Session(Lifecycle::Lock)))
        );
        assert!(w.take_signals().is_empty(), "信号取走就不重复");
    }

    #[test]
    fn input_pulse_fades_over_time() {
        let mut w = Fixture::world();
        w.handle(Event::Key);
        assert!(w.perception().activity > 0.0);
        // 真实节拍约 83 毫秒一次，走满三分钟后活跃度基本忘光。
        for i in 1..=2200u64 {
            Fixture::observe(&mut w, i * 83, 0);
        }
        assert!(
            w.perception().activity < 1e-6,
            "{:?}",
            w.perception().activity
        );
    }

    #[test]
    fn mouse_move_updates_cursor_speed() {
        let mut w = Fixture::world();
        w.handle(Event::Mouse {
            pos: Point::new(0, 0),
            kind: MouseKind::Move,
            now: MonoMs(0),
        });
        w.handle(Event::Mouse {
            pos: Point::new(100, 0),
            kind: MouseKind::Move,
            now: MonoMs(100),
        });
        assert!(w.perception().cursor_speed > 100.0);
        assert_eq!(w.perception().cursor, Some(Point::new(100, 0)));
    }

    #[test]
    fn quit_flushes_the_span_in_progress() {
        let mut w = Fixture::world();
        Fixture::focus(&mut w, "VS Code", Category::Work, 0);
        Fixture::observe(&mut w, 600_000, 0);
        let effects = w.handle(Event::Quit {
            reason: "test".into(),
        });
        assert!(
            effects.iter().any(|e| matches!(e,
                Effect::RecordUsage(span) if span.app == "VS Code" && span.duration_ms() == 600_000
            )),
            "{effects:?}"
        );
        assert!(matches!(effects.last(), Some(Effect::Quit { code: 0 })));
    }

    impl World {
        fn take_usage_nothing(&self) -> bool {
            self.perception().closed_is_empty()
        }
    }
}

#[cfg(test)]
mod head_tests {
    use super::*;

    #[test]
    fn head_center_follows_body_mode() {
        let work = Rect::new(0, 0, 1920, 1040);
        let mut w = World::new(Point::new(900, 752), Point::new(192, 288), work, 1);
        w.handle(Event::Layout {
            size: Point::new(192, 288),
            work,
            head_offset: Point::new(129, 165),
            scale: 1.0,
        });
        w.handle(Event::Observe {
            now: UnixMs(0),
            mono: MonoMs(0),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        let standing = w.head_center();
        assert_eq!(standing, Point::new(900 + 129, 752 + 165));
        // 趴下之后头往右下挪，与画出来的头一致。
        for i in 1..=40u64 {
            for _ in 0..3 {
                let _ = w.handle(Event::Action(crate::stats::Action::Play));
            }
            let _ = w.handle(Event::Observe {
                now: UnixMs(i * 1000),
                mono: MonoMs(i * 1000),
                idle_ms: 0,
                offset_secs: 8 * 3600,
            });
        }
        assert_eq!(w.behavior(), Behavior::Sleep, "{:?}", w.needs());
        let lying = w.head_center();
        assert_eq!(lying.x - standing.x, 142 - 129);
        assert_eq!(lying.y - standing.y, 88 - 69);
    }
}

#[cfg(test)]
mod say_tests {
    use super::*;

    #[test]
    fn long_speech_is_cut_with_an_ellipsis() {
        let work = Rect::new(0, 0, 1920, 1040);
        let mut w = World::new(Point::new(0, 752), Point::new(192, 288), work, 1);
        w.say("喵".repeat(80), MonoMs(0), 1000);
        let speech = w.speech(MonoMs(1)).unwrap().to_string();
        assert_eq!(speech.chars().count(), 48);
        assert!(speech.ends_with('…'));
        w.say("短话".to_string(), MonoMs(0), 1000);
        assert_eq!(w.speech(MonoMs(1)), Some("短话"));
    }

    #[test]
    fn cutting_counts_characters_not_bytes() {
        let work = Rect::new(0, 0, 1920, 1040);
        let mut w = World::new(Point::new(0, 752), Point::new(192, 288), work, 1);
        // 正好 48 个字一个不多，原样保留。
        let exact: String = "喵".repeat(48);
        w.say(exact.clone(), MonoMs(0), 1000);
        assert_eq!(w.speech(MonoMs(1)), Some(exact.as_str()));
        // 第 49 个字才截：留 47 个字加省略号。按字数算，三个字节的中文也只算一个。
        let cut = format!("{}…", "喵".repeat(47));
        w.say("喵".repeat(49), MonoMs(0), 1000);
        assert_eq!(w.speech(MonoMs(1)), Some(cut.as_str()));
        w.say("喵".repeat(50), MonoMs(0), 1000);
        assert_eq!(w.speech(MonoMs(1)), Some(cut.as_str()));
    }
}

#[cfg(test)]
mod mind_tests {
    use super::*;
    use crate::perceive::Lifecycle;

    fn world() -> World {
        let work = Rect::new(0, 0, 1920, 1040);
        let mut w = World::new(Point::new(900, 752), Point::new(192, 288), work, 3);
        w.handle(Event::Layout {
            size: Point::new(192, 288),
            work,
            head_offset: Point::new(129, 165),
            scale: 1.0,
        });
        w
    }

    /// 北京时间 12:00 对应的墙钟毫秒。2026-12-15 04:00:00 UTC。
    const NOON: u64 = 1_797_307_200_000;

    fn observe(w: &mut World, now: u64, mono: u64, idle_ms: u64) {
        let _ = w.handle(Event::Observe {
            now: UnixMs(now),
            mono: MonoMs(mono),
            idle_ms,
            offset_secs: 8 * 3600,
        });
    }

    #[test]
    fn coming_back_at_lunch_makes_the_cat_ask_about_the_meal() {
        let mut w = world();
        // 先起算，别让首次的早上好抢话。
        observe(&mut w, NOON - 3_600_000, 0, 0);
        observe(&mut w, NOON - 3_600_000 + 100, 100, 0);
        assert!(w.speech(MonoMs(100)).is_none());
        // 12:05 解锁，10:35 锁的屏。
        let _ = w.handle(Event::Lifecycle {
            what: Lifecycle::Lock,
            now: UnixMs(NOON - 90 * 60_000),
        });
        let _ = w.handle(Event::Lifecycle {
            what: Lifecycle::Unlock,
            now: UnixMs(NOON + 5 * 60_000),
        });
        observe(&mut w, NOON + 5 * 60_000, 200, 0);
        let speech = w.speech(MonoMs(200)).unwrap().to_string();
        assert!(
            speech.contains("吃饭") || speech.contains("午饭"),
            "午饭时间回来该问吃了什么，却说了 {speech}"
        );
    }

    /// 玩到累坏，吃饱喝足，回窝睡着。此时疲劳 90 多，只靠 `wake` 叫醒撑不过一拍。
    fn asleep() -> World {
        let mut w = world();
        observe(&mut w, NOON, 0, 0);
        observe(&mut w, NOON + 100, 100, 0);
        // 不喂的话它会先喊饿。
        for _ in 0..8 {
            let _ = w.handle(Event::Action(crate::stats::Action::Play));
        }
        let _ = w.handle(Event::Action(crate::stats::Action::Eat));
        let _ = w.handle(Event::Action(crate::stats::Action::Drink));
        observe(&mut w, NOON + 200, 200, 0);
        observe(&mut w, NOON + 300, 300, 0);
        assert_eq!(w.behavior(), Behavior::Sleep, "{:?}", w.needs());
        w
    }

    #[test]
    fn stretch_reminder_wakes_a_sleeping_cat() {
        let mut w = asleep();
        // 主人一直在工作，每秒一拍走一小时。感知层的时长每拍最多记五秒，所以要老老实实走。
        let mut woken_at = None;
        for i in 1..=3600u64 {
            let mono = 300 + i * 1000;
            let now = NOON + mono;
            let _ = w.handle(Event::Focus {
                exe: "VS Code".into(),
                title: "a.rs".into(),
                category: crate::apps::Category::Work,
                pid: 1,
                now: UnixMs(now),
            });
            observe(&mut w, now, mono, 0);
            if w.speech(MonoMs(mono)).is_some() {
                woken_at = Some((i, w.behavior()));
                break;
            }
        }
        let (second, behavior) = woken_at.expect("满 50 分钟该提醒起来走走");
        assert_eq!(second, 3000, "第 50 分钟那一拍");
        assert_ne!(behavior, crate::behavior::Behavior::Sleep, "提醒时猫该醒着");
    }

    #[test]
    fn speaking_wakes_a_sleeping_cat() {
        // 大模型隔了几秒才接话，那时猫可能已经回窝睡着。闭着眼说话不像话，说话先坐起来。
        let mut w = asleep();
        w.say("主人回来啦", MonoMs(300), 5000);
        assert_ne!(w.behavior(), Behavior::Sleep);
        assert_eq!(w.speech(MonoMs(300)), Some("主人回来啦"));
    }

    #[test]
    fn a_speaking_cat_stays_up_until_it_finishes() {
        // 光叫醒一下没用：疲劳还在，不拦的话第二拍它就回窝，气泡对着闭眼的猫挂满五秒。
        let mut w = asleep();
        w.say("主人回来啦", MonoMs(300), 5000);
        let mut mono = 300;
        for _ in 0..200 {
            mono += 83;
            observe(&mut w, NOON + mono, mono, 0);
            if w.speech(MonoMs(mono)).is_none() {
                break;
            }
            assert_ne!(
                w.behavior(),
                Behavior::Sleep,
                "话没说完就睡了，第 {mono} 毫秒"
            );
        }
        assert!(w.speech(MonoMs(mono)).is_none(), "五秒的话该收了");
        // 说完之后累了照常回窝。
        let mut slept = false;
        for _ in 0..600 {
            mono += 83;
            observe(&mut w, NOON + mono, mono, 0);
            if w.behavior() == Behavior::Sleep {
                slept = true;
                break;
            }
        }
        assert!(slept, "说完该回窝，现在 {:?}", w.behavior());
    }

    #[test]
    fn reaching_the_nest_mid_sentence_does_not_sleep() {
        // 累坏的猫正在回窝的路上话来了。走到窝门口话还没说完，也不趴下。
        let mut w = world();
        w.behavior.nest = Point::new(800, 752);
        w.stats.apply_deltas(&[crate::stats::Delta {
            stat: crate::stats::Stat::Fatigue,
            amount: 80.0,
        }]);
        observe(&mut w, NOON, 0, 0);
        assert_eq!(w.behavior(), Behavior::Walk);
        w.say("主人回来啦", MonoMs(0), 5000);
        let mut mono = 0;
        let (mut sat_at_nest, mut slept_early) = (false, false);
        for _ in 0..200 {
            mono += 83;
            observe(&mut w, NOON + mono, mono, 0);
            if w.speech(MonoMs(mono)).is_none() {
                break;
            }
            // 行为层判“走到”的容差是 6 像素，猫会停在窝边一点点上。
            let at_nest = (w.pos.x - w.behavior.nest.x).abs() <= 6 && w.pos.y == w.behavior.nest.y;
            sat_at_nest |= at_nest && w.behavior() == Behavior::Idle;
            slept_early |= w.behavior() == Behavior::Sleep;
        }
        // 窝在一百像素外，一秒多就走到，那时话才说了四分之一。
        assert!(
            sat_at_nest,
            "话说完之前该走到窝坐着，现在 {:?} {:?}",
            w.pos,
            w.behavior()
        );
        assert!(!slept_early, "话没说完就睡了");
    }

    #[test]
    fn petting_from_the_menu_makes_the_cat_happy_and_speak() {
        let mut w = world();
        observe(&mut w, NOON, 0, 0);
        observe(&mut w, NOON + 100, 100, 0);
        let before = w.needs().happiness;
        assert_eq!(MENU_ITEMS[MENU_QUIT], "退出 VooCat");
        let item = MENU_ACTIONS
            .iter()
            .position(|a| *a == crate::stats::Action::Pet)
            .unwrap();
        let _ = w.handle(Event::Menu { item });
        assert!(w.needs().happiness > before);
        assert!(w.speech(MonoMs(100)).is_some());
    }

    /// 冷却期略长一点，排除是冷却期挡住了第二句。
    const AFTER_GAP_MS: u64 = 46_000;

    /// 12:05 解锁，10:35 锁的屏。
    fn lock_and_unlock_at_lunch(w: &mut World) {
        let _ = w.handle(Event::Lifecycle {
            what: Lifecycle::Lock,
            now: UnixMs(NOON - 90 * 60_000),
        });
        let _ = w.handle(Event::Lifecycle {
            what: Lifecycle::Unlock,
            now: UnixMs(NOON + 5 * 60_000),
        });
    }

    #[test]
    fn a_signal_is_answered_once_even_if_nobody_drains() {
        let mut w = world();
        observe(&mut w, NOON - 3_600_000, 0, 0);
        lock_and_unlock_at_lunch(&mut w);
        observe(&mut w, NOON + 5 * 60_000, 10_000, 0);
        let first = w.speech(MonoMs(10_000)).unwrap().to_string();
        assert!(first.contains("午饭"), "{first}");
        // 运行时没来取信号，下一拍同一个 Returned 还在积压里。墙钟拨过冷却期，
        // 喝水提醒也先记成刚说过，这一拍再开口就只能是同一个信号被回答了两次。
        w.mind.restore(Some(UnixMs(NOON + 5 * 60_000)), None);
        let later = NOON + 5 * 60_000 + AFTER_GAP_MS;
        observe(&mut w, later, 20_000, 0);
        assert!(
            w.speech(MonoMs(20_000)).is_none(),
            "同一个信号不该回答两次，却说了 {:?}",
            w.speech(MonoMs(20_000))
        );
    }

    #[test]
    fn signals_wait_for_the_mind_when_a_step_has_no_observe() {
        let mut w = world();
        observe(&mut w, NOON - 3_600_000, 0, 0);
        lock_and_unlock_at_lunch(&mut w);
        // 真实的解锁来自窗口消息，那一轮多半还没到帧点，没有现状事件。运行时这时来取信号，
        // 不能把心思还没看过的拿走，否则解锁的招呼永远说不出来。
        assert!(w.take_signals().is_empty());
        observe(&mut w, NOON + 5 * 60_000, 10_000, 0);
        let speech = w.speech(MonoMs(10_000)).unwrap().to_string();
        assert!(speech.contains("午饭"), "{speech}");
        // 心思看过之后才轮到运行时取，取走就不重复。
        let signals = w.take_signals();
        assert!(
            signals.iter().any(|s| matches!(s, Signal::Returned(_))),
            "{signals:?}"
        );
        assert!(w.take_signals().is_empty());
    }

    #[test]
    fn speech_intent_is_exposed_with_a_reason() {
        let mut w = world();
        observe(&mut w, NOON - 3_600_000, 0, 0);
        lock_and_unlock_at_lunch(&mut w);
        let effects = w.handle(Event::Observe {
            now: UnixMs(NOON + 5 * 60_000),
            mono: MonoMs(200),
            idle_ms: 0,
            offset_secs: 8 * 3600,
        });
        let intent = effects.iter().find_map(|e| match e {
            Effect::Speak { text, reason, .. } => Some((text.clone(), reason.clone())),
            _ => None,
        });
        let (text, reason) = intent.expect("说话意图要作为效果交出去");
        assert_eq!(reason, crate::mind::Reason::Returned { minutes: 95 });
        // 规则版的话已经生效，运行时可以拿更好的说法换掉它。
        assert_eq!(w.speech(MonoMs(200)), Some(text.as_str()));
    }

    #[test]
    fn menu_indexes_outside_the_actions_do_nothing() {
        let mut w = world();
        observe(&mut w, NOON, 0, 0);
        observe(&mut w, NOON + 100, 100, 0);
        // 退出的下标排在全部动作之后，动作的下标永远碰不到它。
        assert_eq!(MENU_QUIT, MENU_ACTIONS.len());
        assert_eq!(MENU_ITEMS.len(), MENU_ACTIONS.len() + 1);
        let before = w.snapshot();
        for item in [MENU_ITEMS.len(), MENU_ITEMS.len() + 1, usize::MAX] {
            assert!(w.handle(Event::Menu { item }).is_empty());
        }
        assert_eq!(w.snapshot(), before);
        assert!(w.speech(MonoMs(100)).is_none());
    }

    #[test]
    fn snapshot_round_trips() {
        let mut w = world();
        let _ = w.handle(Event::Action(crate::stats::Action::Snack));
        let snap = w.snapshot();
        let mut fresh = world();
        assert_ne!(fresh.snapshot(), snap);
        fresh.restore(snap.clone());
        assert_eq!(fresh.snapshot(), snap);
    }

    #[test]
    fn long_catch_up_does_not_nag_about_water_on_startup() {
        let mut w = world();
        // 昨天下午提醒过喝水，存档把这一笔带了回来。
        w.mind.restore(Some(UnixMs(NOON - 20 * 3_600_000)), None);
        let _ = w.handle(Event::CatchUp {
            elapsed_ms: 3_600_000,
        });
        observe(&mut w, NOON, 0, 0);
        assert!(
            w.speech(MonoMs(0)).is_none(),
            "睡了一觉醒来不该拿昨天的旧账催喝水，却说了 {:?}",
            w.speech(MonoMs(0))
        );
        // 从主人回来的这一刻重新起算，一个间隔后照常提醒。
        observe(&mut w, NOON + 55 * 60_000, 1000, 0);
        let speech = w.speech(MonoMs(1000)).unwrap().to_string();
        assert!(speech.contains('喝'), "{speech}");
    }

    #[test]
    fn catch_up_advances_stats_as_sleep() {
        let mut w = world();
        let before = w.needs().hunger;
        let _ = w.handle(Event::CatchUp {
            elapsed_ms: 4 * 3_600_000,
        });
        assert!(w.needs().hunger > before, "睡四小时也会饿");
        assert_eq!(w.needs().fatigue, 0.0);
    }
}

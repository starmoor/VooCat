//! 感知状态机：把传感器事件攒成“现在是什么情况”的单元测试。
//! 子模块导航：焦点段与光标采样单测 `spans_and_cursor`、会议静默单测 `meeting_quiet`。
use super::*;

fn app(name: &str, category: Category) -> AppInfo {
    AppInfo {
        name: name.into(),
        category,
    }
}

#[cfg(test)]
mod meeting_quiet;
#[cfg(test)]
mod spans_and_cursor;

#[cfg(test)]
mod cases {
    use super::*;

    #[test]
    fn idle_then_away_then_return() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        p.tick(MonoMs(0), UnixMs(10_000), 60_000, &mut out);
        assert_eq!(p.presence, Presence::Active);
        assert!(out.is_empty());

        p.tick(MonoMs(83), UnixMs(400_000), IDLE_AFTER_MS, &mut out);
        assert_eq!(p.presence, Presence::Idle);
        p.tick(MonoMs(166), UnixMs(1_000_000), AWAY_AFTER_MS, &mut out);
        assert_eq!(p.presence, Presence::Away);
        assert_eq!(out.len(), 2);

        out.clear();
        p.tick(MonoMs(249), UnixMs(1_100_000), 100, &mut out);
        assert_eq!(p.presence, Presence::Active);
        assert_eq!(
            out[0],
            Signal::PresenceChanged {
                from: Presence::Away,
                to: Presence::Active
            }
        );
        // 走的时间是走开前最后一次输入：两拍倒推出来都是 100_000，不是回来那一下。
        assert_eq!(
            out[1],
            Signal::Returned(Box::new(Away {
                left: UnixMs(100_000),
                back: UnixMs(1_100_000)
            }))
        );
    }

    #[test]
    fn away_ends_the_span_and_ignores_focus_until_back() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
        // 判定离开，当前段在那一刻落定。
        p.tick(MonoMs(0), UnixMs(1_000_000), AWAY_AFTER_MS, &mut out);
        assert!(p.focus.is_none());
        let closed = p.take_closed_spans();
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].end, UnixMs(1_000_000));
        // 人不在时前台再怎么变也不起段，不然不锁屏走开几小时会全记在最后那个窗口上。
        p.focus_changed(
            &app("Chrome", Category::Media),
            "视频",
            UnixMs(1_000_500),
            &mut out,
        );
        assert!(p.focus.is_none());
        // 锁屏同理。
        p.lifecycle(Lifecycle::Lock, UnixMs(1_000_600), &mut out);
        p.focus_changed(
            &app("Chrome", Category::Media),
            "视频",
            UnixMs(1_000_700),
            &mut out,
        );
        assert!(p.focus.is_none());
        // 回来之后下一拍的前台事件才重新起段。
        p.lifecycle(Lifecycle::Unlock, UnixMs(1_100_000), &mut out);
        p.focus_changed(
            &app("Chrome", Category::Media),
            "视频",
            UnixMs(1_100_000),
            &mut out,
        );
        assert_eq!(p.focus.as_ref().map(|f| f.start), Some(UnixMs(1_100_000)));
    }

    #[test]
    fn work_does_not_accumulate_while_idle_or_away() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
        p.tick(MonoMs(0), UnixMs(0), 0, &mut out);
        p.tick(MonoMs(1000), UnixMs(1000), 0, &mut out);
        assert_eq!(p.work_ms, 1000);
        // 人发呆或离开了，焦点还在工作窗口上也不算连续工作。
        p.tick(MonoMs(2000), UnixMs(2000), AWAY_AFTER_MS, &mut out);
        p.tick(MonoMs(3000), UnixMs(3000), AWAY_AFTER_MS, &mut out);
        assert_eq!(p.work_ms, 1000);
        // 走开够久照样清零，哪怕这段时间根本没有焦点。
        p.tick(MonoMs(303_000), UnixMs(303_000), AWAY_AFTER_MS, &mut out);
        assert_eq!(p.work_ms, 0);
    }

    #[test]
    fn backwards_mono_does_not_count_twice() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        p.focus_changed(&app("VS Code", Category::Work), "a.rs", UnixMs(0), &mut out);
        p.tick(MonoMs(1000), UnixMs(1000), 0, &mut out);
        p.tick(MonoMs(500), UnixMs(1001), 0, &mut out);
        p.tick(MonoMs(1100), UnixMs(1100), 0, &mut out);
        // 真实只过了 100 毫秒；基准要是跟着倒退，这一拍会算成 600。
        assert_eq!(p.work_ms, 100);
    }

    #[test]
    fn lock_overrides_idle_and_unlock_restores() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        p.lifecycle(Lifecycle::Lock, UnixMs(5_000), &mut out);
        assert_eq!(p.presence, Presence::Locked);
        // 锁屏期间空闲时长再小也不能回到活跃。
        p.tick(MonoMs(0), UnixMs(6_000), 0, &mut out);
        assert_eq!(p.presence, Presence::Locked);
        out.clear();
        p.lifecycle(Lifecycle::Unlock, UnixMs(7_000), &mut out);
        assert_eq!(p.presence, Presence::Active);
        assert_eq!(
            out[0],
            Signal::PresenceChanged {
                from: Presence::Locked,
                to: Presence::Active
            }
        );
        // 解锁等于回来：带着走开的那一段，从锁屏那一刻算起。
        assert_eq!(
            out[1],
            Signal::Returned(Box::new(Away {
                left: UnixMs(5_000),
                back: UnixMs(7_000)
            }))
        );
        assert_eq!(out[2], Signal::Session(Lifecycle::Unlock));
    }

    #[test]
    fn away_time_keeps_the_first_moment_across_sleep() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        // 12:00 锁屏，12:30 电脑睡下去，13:00 醒来，13:05 解锁。
        p.lifecycle(Lifecycle::Lock, UnixMs(0), &mut out);
        p.lifecycle(Lifecycle::Suspend, UnixMs(30 * 60_000), &mut out);
        p.lifecycle(Lifecycle::Resume, UnixMs(60 * 60_000), &mut out);
        out.clear();
        p.lifecycle(Lifecycle::Unlock, UnixMs(65 * 60_000), &mut out);
        // 睡眠不该把走的时刻改写成 12:30，回来记录仍从锁屏那一刻算。
        assert!(
            out.contains(&Signal::Returned(Box::new(Away {
                left: UnixMs(0),
                back: UnixMs(65 * 60_000)
            }))),
            "{out:?}"
        );
    }

    #[test]
    fn lock_on_wake_does_not_erase_the_absence() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        // 18:00 主人合上盖子走开，20:00 回来唤醒，系统先锁屏，15 秒后才解锁。
        p.lifecycle(Lifecycle::Suspend, UnixMs(0), &mut out);
        p.lifecycle(Lifecycle::Resume, UnixMs(2 * 3_600_000), &mut out);
        out.clear();
        p.lifecycle(Lifecycle::Lock, UnixMs(2 * 3_600_000), &mut out);
        p.lifecycle(Lifecycle::Unlock, UnixMs(2 * 3_600_000 + 15_000), &mut out);
        // 醒来时那次锁屏只隔了 15 秒，不能把两个小时的离开算成 15 秒。
        assert!(
            out.contains(&Signal::Returned(Box::new(Away {
                left: UnixMs(0),
                back: UnixMs(2 * 3_600_000 + 15_000)
            }))),
            "{out:?}"
        );
    }

    #[test]
    fn lock_from_idle_takes_the_lock_time_and_from_away_the_earlier_one() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        // 发呆几分钟还不算走开，之后的锁屏才算走的时刻。
        p.tick(MonoMs(0), UnixMs(3_000), IDLE_AFTER_MS, &mut out);
        assert_eq!(p.presence, Presence::Idle);
        p.lifecycle(Lifecycle::Lock, UnixMs(5_000), &mut out);
        out.clear();
        p.lifecycle(Lifecycle::Unlock, UnixMs(7_000), &mut out);
        assert!(
            out.contains(&Signal::Returned(Box::new(Away {
                left: UnixMs(5_000),
                back: UnixMs(7_000)
            }))),
            "{out:?}"
        );
        // 已经判定离开的，走的时刻取更早的那一次。
        let mut p = Perception::new();
        p.tick(MonoMs(0), UnixMs(1_000_000), AWAY_AFTER_MS, &mut out);
        p.lifecycle(Lifecycle::Lock, UnixMs(1_000_600), &mut out);
        out.clear();
        p.lifecycle(Lifecycle::Unlock, UnixMs(1_100_000), &mut out);
        assert!(
            out.contains(&Signal::Returned(Box::new(Away {
                left: UnixMs(1_000_000),
                back: UnixMs(1_100_000)
            }))),
            "{out:?}"
        );
    }

    #[test]
    fn a_backdated_lock_after_idle_away_takes_the_earlier_time() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        // 断开的会话里空闲时长一直涨，先被判成离开，之后才注入“90 分钟前锁的屏”。
        p.tick(MonoMs(0), UnixMs(10_000_000), AWAY_AFTER_MS, &mut out);
        p.lifecycle(Lifecycle::Lock, UnixMs(10_000_000 - 90 * 60_000), &mut out);
        out.clear();
        p.lifecycle(Lifecycle::Unlock, UnixMs(10_100_000), &mut out);
        assert!(
            out.contains(&Signal::Returned(Box::new(Away {
                left: UnixMs(10_000_000 - 90 * 60_000),
                back: UnixMs(10_100_000)
            }))),
            "{out:?}"
        );
    }

    #[test]
    fn suspend_then_resume_reports_how_long_it_slept() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        p.lifecycle(Lifecycle::Suspend, UnixMs(10_000), &mut out);
        assert_eq!(p.presence, Presence::Away);
        out.clear();
        p.lifecycle(Lifecycle::Resume, UnixMs(10_000 + 7_200_000), &mut out);
        assert_eq!(
            out[0],
            Signal::Resumed {
                slept_ms: 7_200_000
            }
        );
        // 没睡过就醒，不报时长。
        out.clear();
        p.lifecycle(Lifecycle::Resume, UnixMs(20_000_000), &mut out);
        assert!(out.iter().all(|s| matches!(s, Signal::Session(_))));
    }

    #[test]
    fn boot_is_just_a_signal() {
        let mut p = Perception::new();
        let mut out = Vec::new();
        let before = p.presence;
        p.lifecycle(Lifecycle::Boot, UnixMs(1_000), &mut out);
        assert_eq!(p.presence, before);
        assert_eq!(out[0], Signal::Booted);
    }
}

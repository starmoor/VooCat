//! 伴睡不打扰单元测试：跳过睡着同伴与社交中途入睡退出。

use super::cases::{ctx, run};
use super::*;
use crate::{event::PeerCat, perceive::Perception};

fn make_peer(id: &str, x: i32, sleeping: bool) -> PeerCat {
    PeerCat {
        id: id.into(),
        pos: Point::new(x, 752),
        head: Point::new(x + 65, 917),
        facing_left: true,
        sleeping,
    }
}

fn calm_cat() -> BehaviorState {
    let mut b = BehaviorState::new(Point::new(200, 752), 42);
    b.set_wander(WanderFrequency::Off);
    b.awake_budget_ms = 60 * 60_000;
    b
}

#[test]
fn nearest_peer_skips_sleeping_and_picks_awake_peer() {
    let perception = Perception::new();
    let sleeping_only = [make_peer("peer-sleep", 420, true)];
    let mut c = ctx(&perception, Rect::new(200, 752, 192, 288));
    c.peers = &sleeping_only;
    assert!(geom::nearest_peer(&c).is_none(), "仅睡着同伴时应被过滤");

    let mut b = calm_cat();
    for i in 1..=20u64 {
        run(&mut b, &mut c, MonoMs(i * 100), 100);
        assert_ne!(b.current, Behavior::Greet, "不应向睡着同伴发起打招呼");
    }

    let mixed = [
        make_peer("peer-sleep-near", 360, true),
        make_peer("peer-awake-far", 680, false),
    ];
    c.peers = &mixed;
    let picked = geom::nearest_peer(&c).expect("存在清醒同伴时仍应选中");
    assert_eq!(picked.id, "peer-awake-far");
}

#[test]
fn peer_falling_asleep_during_greet_exits_without_nuzzle() {
    let perception = Perception::new();
    let awake = [make_peer("peer-b", 280, false)];
    let asleep = [make_peer("peer-b", 280, true)];
    let mut c = ctx(&perception, Rect::new(200, 752, 192, 288));
    c.peers = &awake;
    let mut b = calm_cat();

    let mut t = 0u64;
    for _ in 0..20 {
        t += 100;
        run(&mut b, &mut c, MonoMs(t), 100);
        if b.current == Behavior::Greet {
            break;
        }
    }
    assert_eq!(b.current, Behavior::Greet);

    c.peers = &asleep;
    t += 100;
    run(&mut b, &mut c, MonoMs(t), 100);
    assert_eq!(b.current, Behavior::Idle, "Greet 中途同伴入睡应退回发呆");
    for _ in 0..25 {
        t += 100;
        run(&mut b, &mut c, MonoMs(t), 100);
        assert!(
            !matches!(
                b.current,
                Behavior::Greet | Behavior::ChasePeer | Behavior::Nuzzle
            ),
            "同伴入睡后不应继续社交：{:?}",
            b.current
        );
    }
}

#[test]
fn peer_falling_asleep_during_chase_peer_exits_and_sets_cooldown() {
    let perception = Perception::new();
    let awake = [make_peer("peer-b", 720, false)];
    let asleep = [make_peer("peer-b", 720, true)];
    let mut c = ctx(&perception, Rect::new(200, 752, 192, 288));
    c.peers = &awake;
    let mut b = calm_cat();

    let mut t = 0u64;
    for _ in 0..40 {
        t += 100;
        run(&mut b, &mut c, MonoMs(t), 100);
        if b.current == Behavior::ChasePeer {
            break;
        }
    }
    assert_eq!(b.current, Behavior::ChasePeer);

    c.peers = &asleep;
    t += 100;
    run(&mut b, &mut c, MonoMs(t), 100);
    assert_eq!(
        b.current,
        Behavior::Idle,
        "ChasePeer 中途同伴入睡应终止追逐"
    );
    assert!(
        !b.runner.cooldowns.is_peer_ready(MonoMs(t)),
        "ChasePeer 中途终止应写入同伴社交冷却"
    );
}

#[test]
fn peer_falling_asleep_during_nuzzle_exits_early_while_missing_keeps_nuzzle() {
    let reach_nuzzle = || {
        let perception = Perception::new();
        let awake = [make_peer("peer-b", 280, false)];
        let mut c = ctx(&perception, Rect::new(200, 752, 192, 288));
        c.peers = &awake;
        let mut b = calm_cat();
        let mut t = 0u64;
        for _ in 0..40 {
            t += 100;
            run(&mut b, &mut c, MonoMs(t), 100);
            if b.current == Behavior::Nuzzle {
                break;
            }
        }
        assert_eq!(b.current, Behavior::Nuzzle);
        (b, c.window, t)
    };

    // 同伴仍在列表中但已入睡：立即退出 Nuzzle 并进入冷却。
    let perception = Perception::new();
    let (mut b, win, mut t) = reach_nuzzle();
    let asleep = [make_peer("peer-b", 280, true)];
    let mut c = ctx(&perception, win);
    c.peers = &asleep;
    t += 100;
    run(&mut b, &mut c, MonoMs(t), 100);
    assert_eq!(
        b.current,
        Behavior::Idle,
        "Nuzzle 中途同伴入睡应提前退出回发呆"
    );
    assert!(
        !b.runner.cooldowns.is_peer_ready(MonoMs(t)),
        "Nuzzle 中途提前退出应写入同伴社交冷却"
    );

    // 同伴彻底消失（不在 ctx.peers 中）：保留既有语义，不提前打断 Nuzzle。
    let (mut b2, win2, mut t2) = reach_nuzzle();
    let mut c2 = ctx(&perception, win2);
    c2.peers = &[];
    t2 += 100;
    run(&mut b2, &mut c2, MonoMs(t2), 100);
    assert_eq!(
        b2.current,
        Behavior::Nuzzle,
        "同伴消失应保持既有 Nuzzle 未到期不提前退出的语义"
    );
}

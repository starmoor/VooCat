//! 确定性种子化状态机不变量 Fuzz 测试：随机交错窗口、布局、DPI、隐私、菜单、倒退时钟与拖拽事件。
//! 子模块导航：随机源、窗口生成与状态不变量断言 checks。

mod checks;

use super::{
    terrain_jump::{WORK, land_cat_on_window, tracked, world_on_floor},
    *,
};
use crate::{terrain::MAX_PLATFORMS, time::UnixMs};
use checks::{Rng, assert_grounded, assert_pose_finite, random_windows};

fn run_fuzz_seed(seed: u64, steps: usize) {
    let mut rng = Rng(seed | 1);
    let mut w = world_on_floor(500);
    let mut mono = 200u64;
    let mut cur_area = WORK;
    let mut dragging = false;
    let mut grace_walks_seen = 0usize;

    // 先落到一扇窗口上，确保早期即覆盖窗顶随动与失撑宽限分支。
    let initial_win = Rect::new(320, 620, 520, 300);
    land_cat_on_window(&mut w, 1, 10, initial_win, &mut mono);

    for step in 0..steps {
        let prev_grace_walk = if w.support_lost() && w.behavior() == Behavior::Walk {
            w.behavior.walk_target_for_test()
        } else {
            None
        };
        let was_privacy = w.cover.is_active() || w.perception().password_focus;

        let roll = rng.usize(100);
        let mut is_layout = false;
        let mut is_privacy_off = false;
        let (label, event) = match roll {
            0..=34 => {
                mono = mono.saturating_add(rng.i32_range(8, 120) as u64);
                ("Tick", Event::Tick { now: MonoMs(mono) })
            }
            35..=44 => {
                mono = mono.saturating_add(rng.i32_range(30, 250) as u64);
                (
                    "Observe",
                    Event::Observe {
                        now: UnixMs(1_700_000_000_000 + mono),
                        mono: MonoMs(mono),
                        idle_ms: rng.i32_range(0, 12_000) as u64,
                        offset_secs: 8 * 3600,
                    },
                )
            }
            45..=57 => {
                let count = if rng.usize(25) == 0 { 72 } else { rng.usize(8) };
                (
                    "Windows",
                    Event::Windows(random_windows(&mut rng, cur_area, count)),
                )
            }
            58..=69 => {
                let id = w
                    .tracked_window()
                    .unwrap_or_else(|| (rng.usize(4) as u64) + 1);
                let state = match rng.usize(5) {
                    0 => None,
                    1 => {
                        let mut tw = tracked(
                            id,
                            (id as u32) * 10,
                            Rect::new(rng.i32_range(100, 900), rng.i32_range(260, 820), 420, 260),
                        );
                        tw.minimized = rng.usize(2) == 0;
                        tw.cloaked = !tw.minimized;
                        Some(tw)
                    }
                    _ => {
                        let base = w
                            .support_rect
                            .unwrap_or_else(|| Rect::new(320, 620, 520, 300));
                        let moved = Rect::new(
                            base.x + rng.i32_range(-80, 80),
                            base.y + rng.i32_range(-40, 40),
                            base.w,
                            base.h,
                        );
                        Some(tracked(id, (id as u32) * 10, moved))
                    }
                };
                (
                    "WindowTracked",
                    Event::WindowTracked {
                        id,
                        state,
                        now: MonoMs(mono),
                    },
                )
            }
            70..=76 => {
                is_layout = true;
                let h = rng.i32_range(960, 1080);
                cur_area = Rect::new(0, 0, 1920, h);
                let cur_scale: f32 = match rng.usize(3) {
                    0 => 1.0,
                    1 => 1.25,
                    _ => 1.5,
                };
                let cur_size = Point::new(
                    (192.0 * cur_scale).round() as i32,
                    (288.0 * cur_scale).round() as i32,
                );
                let areas = if rng.usize(4) == 0 {
                    vec![cur_area, Rect::new(1920, 0, 1920, 1040)]
                } else {
                    vec![cur_area]
                };
                let work = areas
                    .iter()
                    .copied()
                    .reduce(Rect::union)
                    .unwrap_or(cur_area);
                (
                    "Layout",
                    Event::Layout {
                        size: cur_size,
                        work,
                        areas,
                        head_offset: Point::new(
                            (129.0 * cur_scale).round() as i32,
                            (165.0 * cur_scale).round() as i32,
                        ),
                        scale: cur_scale,
                    },
                )
            }
            77..=81 => {
                let focused = rng.usize(2) == 0;
                is_privacy_off = !focused;
                (
                    "PasswordFocus",
                    Event::PasswordFocus {
                        focused,
                        now: MonoMs(mono),
                    },
                )
            }
            82..=86 => {
                // 仅选喂食/摸头/玩耍/零食等非退出项（避开 MENU_QUIT）。
                let item = rng.usize(MENU_ACTIONS.len());
                (
                    "Menu",
                    Event::Menu {
                        item,
                        now: MonoMs(mono),
                    },
                )
            }
            87..=90 => {
                let back = mono.saturating_sub(rng.i32_range(1, 5_000) as u64);
                ("BackTick", Event::Tick { now: MonoMs(back) })
            }
            91..=96 => {
                if !dragging {
                    dragging = true;
                    (
                        "DragStart",
                        Event::DragStart {
                            pos: Point::new(w.pos.x + 50, w.pos.y + 150),
                        },
                    )
                } else {
                    (
                        "DragDelta",
                        Event::DragDelta {
                            dx: rng.i32_range(-220, 220),
                            dy: rng.i32_range(-220, 220),
                        },
                    )
                }
            }
            _ => {
                dragging = false;
                ("DragEnd", Event::DragEnd)
            }
        };

        let effects = w.handle(event);

        // 偶发发起一次跳跃请求，覆盖助跑与宽限期交错场景。
        if step % 19 == 0 {
            let _ = w.request_jump(None, MonoMs(mono));
        }

        // 不变量 1：平台总数永不超过 MAX_PLATFORMS（64）。
        assert!(
            w.terrain().platforms().len() <= MAX_PLATFORMS,
            "seed={seed:#x} step={step} ({label}) 平台数超限：{}",
            w.terrain().platforms().len()
        );

        // 不变量 2：隐私捂眼期间不发出任何意外 Effect::Speak。
        let is_privacy = w.cover.is_active() || w.perception().password_focus;
        if (was_privacy || is_privacy) && !is_privacy_off {
            assert!(
                !effects.iter().any(|e| matches!(e, Effect::Speak { .. })),
                "seed={seed:#x} step={step} ({label}) 隐私态意外发出 Speak：{effects:?}"
            );
        }

        // 不变量 3：宽限期内同一段 Walk 的目标坐标不得被原地改写。
        if !is_layout
            && let Some((prev_started, prev_target)) = prev_grace_walk
            && w.support_lost()
            && w.behavior() == Behavior::Walk
            && let Some((cur_started, cur_target)) = w.behavior.walk_target_for_test()
            && cur_started == prev_started
        {
            grace_walks_seen += 1;
            assert_eq!(
                cur_target, prev_target,
                "seed={seed:#x} step={step} ({label}) 宽限期内 Walk.target 被原地改写"
            );
        }

        // 不变量 4：非物理、非开箱、非失撑宽限态不得滞空。
        assert_grounded(&w, seed, step, label);

        // 不变量 5：姿态数值全部有限。
        let pose = w.pose(MonoMs(mono));
        assert_pose_finite(&pose, seed, step);
    }

    assert!(!w.is_done(), "seed={seed:#x} 不应意外退出");
    let _ = grace_walks_seen;
}

#[test]
fn seeded_state_machine_invariants_hold() {
    for seed in [
        0xF00D_CAFE_1234_5678,
        0x1357_9BDF_2468_ACE0,
        0xDEAD_BEEF_0000_0007,
    ] {
        run_fuzz_seed(seed, 1_500);
    }
}

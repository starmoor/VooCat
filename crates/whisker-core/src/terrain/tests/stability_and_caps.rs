//! 稳定门控（INV-T9）与平台/分段上限（INV-T10）回归测试。

use super::*;

#[test]
fn inv_t9_stability_gate_applies_to_jump_only_and_stops_slow_drift() {
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);
    let id = SurfaceId::WindowTop { id: 1, pid: 1 };

    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 300, 760, 500, 200)],
        MonoMs(100),
    );
    let p0 = map.find_platform(id, 500).unwrap();
    assert!(!map.is_stable(&p0, MonoMs(100 + SURFACE_STABLE_MS - 1)));
    assert!(map.is_stable(&p0, MonoMs(100 + SURFACE_STABLE_MS)));
    // Drop 瞬时吸附与扫描不受 1200ms 限制，且命中的就是该窗。
    assert_eq!(map.snap_on_entry(Point::new(500, 758)).unwrap().id, id);
    assert_eq!(
        map.sweep_landing(Point::new(500, 700), Point::new(500, 800))
            .unwrap()
            .1
            .id,
        id
    );

    // 相对锚点 6px 以内抖动沿用原 stable_since。
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 306, 754, 500, 200)],
        MonoMs(1000),
    );
    let p1 = map.find_platform(id, 500).unwrap();
    assert_eq!(p1.stable_since, MonoMs(100));
    assert!(map.is_stable(&p1, MonoMs(1300)));

    // 连续慢拖：300 -> 305 -> 310，累计偏离锚点 10 > 6，必须在 1100ms 重置稳定时刻。
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 305, 760, 500, 200)],
        MonoMs(1050),
    );
    assert_eq!(
        map.find_platform(id, 500).unwrap().stable_since,
        MonoMs(100)
    );
    let next_rect = Rect::new(310, 760, 500, 200);
    let (segs, _) = map.clip_tracked_window(id, next_rect);
    map.apply_tracked_update(id, next_rect, &segs, MonoMs(1400));
    let p2 = map.find_platform(id, 500).unwrap();
    assert_eq!(p2.stable_since, MonoMs(1400));
    assert!(!map.is_stable(&p2, MonoMs(2599)));
}

#[test]
fn inv_t10_caps_platforms_and_segments_while_keeping_work_floor() {
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);

    let many: Vec<WindowInfo> = (1..=120u64)
        .map(|i| {
            win(
                i,
                1,
                200 + (i as i32 % 10) * 5,
                300 + (i as i32) * 5,
                600,
                4,
            )
        })
        .collect();
    map.rebuild(2, area, pw, 1.0, &many, MonoMs(0));
    assert_eq!(map.platforms().len(), MAX_PLATFORMS);
    assert_eq!(map.work_floor().id, SurfaceId::WorkFloor(2));
    assert!(map.platforms().last().unwrap().id.is_work_floor());

    // 单个宽窗口被 10 条窄遮挡拆成 11 段，最窄段 [100, 300] 被淘汰，最宽段 [3020, 4100] 被保留。
    let wide_area = Rect::new(0, 0, 5000, 1040);
    let mut windows = Vec::new();
    for i in 0..10i32 {
        windows.push(win((i + 1) as u64, 1, 300 + i * 300, 350, 20, 100));
    }
    windows.push(win(99, 1, 100, 400, 4000, 200));
    map.rebuild(0, wide_area, pw, 1.0, &windows, MonoMs(0));
    let segs: Vec<Platform> = map
        .platforms()
        .iter()
        .copied()
        .filter(|p| p.id == SurfaceId::WindowTop { id: 99, pid: 1 })
        .collect();
    assert_eq!(segs.len(), MAX_SEGMENTS_PER_WINDOW);
    assert!(segs.iter().all(|s| s.raw_l != 100));
    assert!(segs.iter().any(|s| s.raw_l == 3020 && s.raw_r == 4100));
    for (i, seg) in segs.iter().enumerate() {
        assert_eq!(seg.seg, i as u8);
        if i > 0 {
            assert!(seg.raw_l > segs[i - 1].raw_l);
        }
    }
}

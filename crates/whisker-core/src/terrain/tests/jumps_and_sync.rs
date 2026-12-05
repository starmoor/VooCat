//! 跳跃可达性分类、快通道同步、落地扫掠边界与全屏背景墙截断单元测试。

use super::*;

#[test]
fn classify_and_reachable_jumps_cover_overlap_hop_and_prefer_x() {
    assert_eq!(
        classify_jump(0.0, 24.1, false, false),
        Some(JumpKind::JumpUp)
    );
    assert_eq!(
        classify_jump(260.0, 280.0, false, false),
        Some(JumpKind::JumpUp)
    );
    assert_eq!(classify_jump(260.1, 280.0, false, false), None);
    assert_eq!(
        classify_jump(32.0, 24.0, false, false),
        Some(JumpKind::HopAcross)
    );
    assert_eq!(classify_jump(31.9, 0.0, false, false), None);
    assert_eq!(classify_jump(100.0, 0.0, true, true), None);
    assert_eq!(
        classify_jump(100.0, 0.0, true, false),
        Some(JumpKind::HopAcross)
    );
    assert_eq!(
        classify_jump(320.0, -520.0, false, false),
        Some(JumpKind::JumpDown)
    );
    assert_eq!(classify_jump(0.0, -520.1, false, false), None);
    assert_eq!(classify_jump(-1.0, 50.0, false, false), None);
    assert_eq!(classify_jump(f64::NAN, 50.0, false, false), None);
    assert_eq!(classify_jump(50.0, f64::INFINITY, false, false), None);

    // 重叠 HopAcross：WorkFloor(998) 与 y=974（up == 24.0）之间双向可达，且就近起跳。
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);
    let low_id = SurfaceId::WindowTop { id: 1, pid: 1 };
    let full_id = SurfaceId::WindowTop { id: 2, pid: 1 };
    map.rebuild(0, area, pw, 1.0, &[win(1, 1, 200, 974, 800, 60)], MonoMs(0));
    let wf = map.work_floor();
    let low = map.find_platform(low_id, 500).unwrap();

    let from_wf = map.reachable_jumps(&wf, 500, MonoMs(5000), true, None);
    let c_up = from_wf
        .iter()
        .find(|c| c.target == low_id)
        .expect("应能从地板平跳上 y=974 窗");
    assert_eq!(c_up.kind, JumpKind::HopAcross);
    assert_eq!((c_up.takeoff_x - 500).abs(), 0);
    assert_eq!((c_up.land_x - c_up.takeoff_x).abs(), 32);

    let from_low = map.reachable_jumps(&low, 500, MonoMs(5000), true, None);
    let c_dn = from_low
        .iter()
        .find(|c| c.target == wf.id)
        .expect("应能从 y=974 窗就近跳回地板");
    assert_eq!(c_dn.kind, JumpKind::HopAcross);
    assert_eq!(c_dn.takeoff_x, 500);

    // 满宽窗口同样可双向 HopAcross。
    map.rebuild(0, area, pw, 1.0, &[win(2, 1, 0, 974, 1920, 60)], MonoMs(0));
    let full = map.find_platform(full_id, 900).unwrap();
    assert!(
        map.reachable_jumps(&full, 900, MonoMs(5000), true, None)
            .iter()
            .any(|c| c.target == wf.id)
    );

    // prefer_x 超出单跳上限时应朝偏好方向夹紧到最远落点（300 + 320 = 620）。
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(3, 1, 100, 700, 228, 100)],
        MonoMs(0),
    );
    let high = map
        .find_platform(SurfaceId::WindowTop { id: 3, pid: 1 }, 200)
        .unwrap();
    let toward = map.reachable_jumps(&high, 200, MonoMs(5000), true, Some(1500));
    let c_pref = toward.iter().find(|c| c.target == wf.id).unwrap();
    assert_eq!(c_pref.takeoff_x, high.safe_r);
    assert_eq!(c_pref.land_x, high.safe_r + 320);

    // 贴顶 246 窗不能向上或等高跳（`dst.y <= cur.y`），但允许向更低的窗（含 `y=262` 的下坡 HopAcross，因 `h1=0, h2>0`）。
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[
            win(7, 1, 0, 246, 180, 100),
            win(4, 1, 200, 246, 400, 200),
            win(5, 1, 650, 262, 400, 200),
            win(6, 1, 200, 500, 400, 200),
        ],
        MonoMs(0),
    );
    let flush = map
        .find_platform(SurfaceId::WindowTop { id: 4, pid: 1 }, 400)
        .unwrap();
    let cands = map.reachable_jumps(&flush, 400, MonoMs(5000), true, None);
    assert!(cands.iter().all(|c| c.land_y > flush.y));
    assert!(
        cands
            .iter()
            .all(|c| c.target != SurfaceId::WindowTop { id: 7, pid: 1 })
    );
    assert!(cands.iter().any(|c| {
        c.target == SurfaceId::WindowTop { id: 5, pid: 1 } && c.kind == JumpKind::HopAcross
    }));
    assert!(cands.iter().any(
        |c| c.target == SurfaceId::WindowTop { id: 6, pid: 1 } && c.kind == JumpKind::JumpDown
    ));
}

#[test]
fn apply_tracked_update_syncs_lower_windows_and_sanitizes_inputs() {
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);
    let top_id = SurfaceId::WindowTop { id: 1, pid: 1 };
    let bot_id = SurfaceId::WindowTop { id: 2, pid: 1 };
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 200, 350, 400, 200), win(2, 1, 200, 500, 800, 200)],
        MonoMs(0),
    );
    // 初始下方窗 [200, 600] 被挡住，只剩 [600, 1000]。
    let b0 = map.find_platform(bot_id, 500).unwrap();
    assert_eq!((b0.raw_l, b0.raw_r), (600, 1000));

    // 上窗移走后，下窗应立刻同步露出完整 [200, 1000]，且忽略伪造的他窗/WorkFloor 段。
    let moved = Rect::new(1100, 350, 400, 200);
    let (mut segs, _) = map.clip_tracked_window(top_id, moved);
    segs.push(map.work_floor());
    segs.push(b0);
    map.apply_tracked_update(top_id, moved, &segs, MonoMs(200));

    let b1 = map.find_platform(bot_id, 500).unwrap();
    assert_eq!((b1.raw_l, b1.raw_r), (200, 1000));
    assert_eq!(
        map.platforms()
            .iter()
            .filter(|p| p.id.is_work_floor())
            .count(),
        1
    );
    assert_eq!(map.platforms().iter().filter(|p| p.id == top_id).count(), 1);
}

#[test]
fn snap_sweep_edges_clear_history_and_degenerate_area() {
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);
    let w1 = SurfaceId::WindowTop { id: 1, pid: 1 };
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 300, 500, 600, 100), win(2, 1, 200, 700, 800, 100)],
        MonoMs(0),
    );

    // snap_on_entry 边界：-4..=+2。
    assert_eq!(map.snap_on_entry(Point::new(500, 496)).unwrap().id, w1);
    assert_eq!(map.snap_on_entry(Point::new(500, 502)).unwrap().id, w1);
    assert!(map.snap_on_entry(Point::new(500, 495)).is_none());
    assert!(map.snap_on_entry(Point::new(500, 503)).is_none());

    // 斜向插值与 dy == 0。
    let (xc, hit) = map
        .sweep_landing(Point::new(200, 400), Point::new(800, 600))
        .unwrap();
    assert_eq!(hit.id, w1);
    assert_eq!(xc, 500);
    assert_eq!(
        map.sweep_landing(Point::new(500, 500), Point::new(500, 500))
            .unwrap()
            .1
            .id,
        w1
    );
    assert!(
        map.sweep_landing(Point::new(500, 600), Point::new(500, 400))
            .is_none()
    );

    // clear_history 清掉旧 WindowTop，仅留 WorkFloor。
    map.clear_history();
    assert_eq!(map.platforms().len(), 1);
    assert!(map.platforms()[0].id.is_work_floor());
    assert!(map.window_rect_of(w1).is_none());

    // 非正 area 不收录任何窗口。
    map.rebuild(
        0,
        Rect::new(100, 0, 0, 1000),
        pw,
        1.0,
        &[win(1, 1, 0, 300, 500, 300)],
        MonoMs(0),
    );
    assert!(map.window_rect_of(w1).is_none());

    // 快通道裁剪仅使用上方遮挡窗。
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 300, 500, 600, 100), win(2, 1, 200, 700, 800, 100)],
        MonoMs(0),
    );
    let (segs_w1, has_occ_1) = map.clip_tracked_window(w1, Rect::new(300, 720, 600, 100));
    assert!(!has_occ_1);
    assert_eq!(segs_w1.len(), 1);
    let (segs_w2, has_occ_2) = map.clip_tracked_window(
        SurfaceId::WindowTop { id: 2, pid: 1 },
        Rect::new(300, 550, 600, 100),
    );
    assert!(has_occ_2);
    assert!(segs_w2.is_empty());
}

#[test]
fn rect_covers_area_handles_tolerance_and_extremes() {
    let area = Rect::new(-1920, 40, 1920, 1040);
    let cases = [
        (area, 1.0, true),
        (Rect::new(-1933, 27, 1946, 1066), 1.0, true),
        (Rect::new(-1918, 42, 1916, 1036), 1.0, true),
        (Rect::new(-1917, 40, 1914, 1040), 1.0, false),
        (Rect::new(-1916, 44, 1912, 1032), 2.0, true),
        (Rect::new(-1915, 40, 1910, 1040), 2.0, false),
        (Rect::new(0, 0, 0, 10), 1.0, false),
    ];
    for (r, s, want) in cases {
        assert_eq!(rect_covers_area(r, area, s), want, "{r:?}@{s}");
    }
    assert!(!rect_covers_area(
        Rect::new(1, 1, 1, 1),
        Rect::new(0, 0, 3, 3),
        1.0
    ));
    let hi = Rect::new(i32::MAX - 20, 0, 20, 20);
    assert!(rect_covers_area(hi, hi, 1.0));
}

#[test]
fn backdrop_cuts_terrain_and_blockers() {
    let (area, pw) = (Rect::new(0, 0, 1920, 1040), pet_win(1.0));
    let (popup, hidden) = (win(1, 1, 200, 500, 300, 520), win(2, 2, 700, 500, 400, 520));
    let mut fs = win(3, 3, 0, 0, 1920, 1080);
    fs.fullscreen = true;
    let max = win(4, 4, 2, 2, 1916, 1036);
    let mut min_max = win(5, 5, 0, 0, 1920, 1040);
    min_max.minimized = true;
    let mut other_fs = win(6, 6, 1912, 0, 1928, 1080);
    other_fs.fullscreen = true;
    let mut map = TerrainMap::new(0, area, pw, 1.0);
    let p_id = SurfaceId::WindowTop { id: 1, pid: 1 };
    let h_id = SurfaceId::WindowTop { id: 2, pid: 2 };
    for wall in [fs, max] {
        let list = [min_max.clone(), popup.clone(), wall, hidden.clone()];
        map.rebuild(0, area, pw, 1.0, &list, MonoMs(0));
        assert!(map.window_rect_of(p_id).is_some() && map.window_rect_of(h_id).is_none());
        let blk = blocking_windows(&list, area, pw, 1.0);
        assert_eq!(blk.len(), 1);
        assert_eq!(blk[0].id, p_id);
        assert!(find_floating_window(&list, 1, 1, area, 1.0).is_some());
        assert!(find_floating_window(&list, 2, 2, area, 1.0).is_none());
        let p_plat = map.platforms().iter().find(|p| p.id == p_id).unwrap();
        assert!(is_jump_down_landing_clear(
            &map,
            &list,
            p_plat,
            &map.work_floor(),
            850
        ));
    }
    map.rebuild(0, area, pw, 1.0, &[other_fs, hidden], MonoMs(0));
    assert!(map.window_rect_of(h_id).is_some());
}

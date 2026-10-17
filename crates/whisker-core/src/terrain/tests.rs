//! 地形管线单元测试：无悬空无裁顶（INV-T1）、遮挡减法（INV-T3）、稳定门控（INV-T9）、有界上限（INV-T10）、跳跃规划与快通道同步。

use crate::{apps::Category, behavior::clamp_point};

use super::*;

fn win(id: u64, pid: u32, x: i32, y: i32, w: i32, h: i32) -> WindowInfo {
    WindowInfo {
        id,
        pid,
        rect: Rect::new(x, y, w, h),
        title: format!("win-{id}"),
        app: "app.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: false,
    }
}

fn pet_win(scale: f32) -> Rect {
    Rect::new(
        0,
        0,
        (192.0 * scale).round() as i32,
        (288.0 * scale).round() as i32,
    )
}

#[test]
fn inv_t1_all_platforms_respect_clamp_point_and_odd_width() {
    for scale in [0.5f32, 1.0, 1.25, 1.5, 2.0, 3.0] {
        // 按 scale 放大工作区，确保每个缩放下都有互不遮挡的合法 WindowTop（避免假阳性）。
        let area = Rect::new(
            -scale_px(1920.0, scale),
            scale_px(40.0, scale),
            scale_px(1920.0, scale),
            scale_px(1040.0, scale),
        );
        let mut pw = pet_win(scale);
        pw.w |= 1; // 故意取奇数宽度验证 max_foot_x 对齐。
        let min_stand_y = area.y + foot_off_y(scale);
        let min_jump_y = min_stand_y + scale_px(APEX_CLEARANCE, scale);
        let max_win_y = work_floor_foot_y(&area, &pw, scale) - scale_px(MIN_STEP_HEIGHT, scale);
        let mid_y = (min_jump_y + max_win_y) / 2;

        // 水平互不重叠：左贴顶仅站立窗、中常规窗、右超宽贴边底窗。
        let windows = vec![
            win(1, 10, area.x, min_stand_y, scale_px(420.0, scale), 200),
            win(
                2,
                10,
                area.x + scale_px(600.0, scale),
                mid_y,
                scale_px(500.0, scale),
                200,
            ),
            win(
                3,
                10,
                area.x + scale_px(1200.0, scale),
                max_win_y,
                scale_px(900.0, scale),
                120,
            ),
            // 高于顶空且不挡住下面三窗的窄窗。
            win(
                4,
                10,
                area.x + scale_px(460.0, scale),
                area.y,
                scale_px(80.0, scale),
                300,
            ),
        ];
        let mut map = TerrainMap::new(0, area, pw, scale);
        map.rebuild(0, area, pw, scale, &windows, MonoMs(100));

        let win_count = map
            .platforms()
            .iter()
            .filter(|p| !p.id.is_work_floor())
            .count();
        assert_eq!(
            win_count, 3,
            "scale={scale} 应保留 3 条互不遮挡的 WindowTop"
        );
        for p in map.platforms() {
            for fx in [p.safe_l, p.safe_r] {
                let top_left = foot_to_win(Point::new(fx, p.y), &pw, scale);
                let clamped = clamp_point(top_left, &area, &pw);
                assert_eq!(
                    top_left, clamped,
                    "scale={scale} p={p:?} fx={fx} 越过 clamp_point"
                );
            }
            if !p.id.is_work_floor() {
                assert!(p.y >= min_stand_y, "scale={scale} p={p:?} 低于站立顶空");
                assert!(p.y <= max_win_y, "scale={scale} p={p:?} 侵入底部剔除带");
                assert!(p.width() >= scale_px(MIN_WALK_SPAN, scale));
                if p.y < min_jump_y {
                    assert!(!map.is_jump_target_allowed(p, MonoMs(10_000), false));
                }
            }
        }
    }

    // 246px 仅站立贴顶窗允许 Drop/站立，但禁止作为自主跳跃目标。
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(1, 1, 200, 246, 500, 300), win(2, 1, 800, 262, 500, 300)],
        MonoMs(0),
    );
    let p_flush = map
        .find_platform(SurfaceId::WindowTop { id: 1, pid: 1 }, 400)
        .expect("246 贴顶窗应允许站立");
    assert!(!map.is_jump_target_allowed(&p_flush, MonoMs(5000), false));
    let p_clear = map
        .find_platform(SurfaceId::WindowTop { id: 2, pid: 1 }, 1000)
        .expect("262 窗应允许站立与跳跃");
    assert!(map.is_jump_target_allowed(&p_clear, MonoMs(5000), false));

    // 底部剔除带：work_floor = 752 + 246 = 998，975 > 974 应剔除，974 保留。
    map.rebuild(
        0,
        area,
        pw,
        1.0,
        &[win(3, 1, 200, 975, 500, 100), win(4, 1, 800, 974, 500, 100)],
        MonoMs(0),
    );
    assert!(
        map.find_platform(SurfaceId::WindowTop { id: 3, pid: 1 }, 400)
            .is_none()
    );
    assert!(
        map.find_platform(SurfaceId::WindowTop { id: 4, pid: 1 }, 1000)
            .is_some()
    );
}

#[test]
fn inv_t3_top_down_occlusion_splits_and_high_windows_still_occlude() {
    let area = Rect::new(0, 0, 1920, 1040);
    let pw = pet_win(1.0);
    let mut map = TerrainMap::new(0, area, pw, 1.0);

    // 1. 高于顶空（y=10）的窗口自身不成平台，但仍挡住下方窗（y=400）中段 [600, 900]。
    // 2. 紧贴上方（bottom == 400）的平铺窗不误杀 y=400。
    let windows = vec![
        win(10, 1, 600, 10, 300, 500),
        win(11, 1, 200, 200, 1200, 200),
        win(20, 1, 200, 400, 1200, 300),
    ];
    map.rebuild(0, area, pw, 1.0, &windows, MonoMs(0));
    assert!(
        map.find_platform(SurfaceId::WindowTop { id: 10, pid: 1 }, 700)
            .is_none()
    );
    let segs: Vec<Platform> = map
        .platforms()
        .iter()
        .copied()
        .filter(|p| p.id == SurfaceId::WindowTop { id: 20, pid: 1 })
        .collect();
    assert_eq!(segs.len(), 2, "中段被遮挡应拆成 2 段: {segs:?}");
    assert_eq!((segs[0].seg, segs[0].raw_l, segs[0].raw_r), (0, 200, 600));
    assert_eq!((segs[1].seg, segs[1].raw_l, segs[1].raw_r), (1, 900, 1400));

    // 3. 左半、右半、全覆盖。
    let full_cover = vec![
        win(1, 1, 100, 300, 1500, 200),
        win(2, 1, 200, 400, 1000, 200),
    ];
    map.rebuild(0, area, pw, 1.0, &full_cover, MonoMs(0));
    assert!(
        map.find_platform(SurfaceId::WindowTop { id: 2, pid: 1 }, 500)
            .is_none()
    );

    let sides = vec![
        win(1, 1, 200, 350, 200, 100),
        win(2, 1, 1000, 350, 200, 100),
        win(3, 1, 200, 400, 1000, 200),
    ];
    map.rebuild(0, area, pw, 1.0, &sides, MonoMs(0));
    let mid = map
        .find_platform(SurfaceId::WindowTop { id: 3, pid: 1 }, 700)
        .unwrap();
    assert_eq!((mid.raw_l, mid.raw_r), (400, 1000));
}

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

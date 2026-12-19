//! 区域覆盖容差极值与全屏/最大化背景墙截断地形和遮挡窗口单元测试。

use super::*;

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

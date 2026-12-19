//! 地形管线单元测试：无悬空无裁顶（INV-T1）、遮挡减法（INV-T3）、稳定门控（INV-T9）、有界上限（INV-T10）、跳跃规划与快通道同步。
//! 子模块导航：跳跃可达性、快通道同步与背景墙截断测试 `jumps_and_sync`、稳定门控与上限测试 `stability_and_caps`。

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

mod jumps_and_sync;
mod stability_and_caps;

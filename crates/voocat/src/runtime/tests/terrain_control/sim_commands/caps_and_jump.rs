//! 运行时 `sim-windows` 平台上限截断与 `sim-jump` 自动选目标及跳回地面测试。

use serde_json::{Value, json};
use whisker_core::{
    geom::{Point, Rect},
    terrain::MAX_PLATFORMS,
    time::MonoMs,
};

use super::super::super::{app, monitors, terrain::place_cat_on_window};
use crate::runtime::{control, status};

#[test]
fn sim_windows_caps_platforms_at_64_and_sim_jump_auto_and_floor() {
    let (mut app, _rx) = app(monitors(), Point::new(400, 752), None);
    let many: Vec<Value> = (0..65usize)
        .map(|i| {
            let x = (i % 9) as i32 * 200 + 20;
            let y = 280 + (i / 9) as i32 * 60;
            json!({"id": i + 1, "x": x, "y": y, "w": 180, "h": 20})
        })
        .collect();
    let reply = control::handle(
        &mut app,
        control::parse(&json!({"cmd": "sim-windows", "windows": many}).to_string()).unwrap(),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["count"], 65);
    let plats = status::status(&app)["platforms"].as_array().unwrap().len();
    assert_eq!(plats, MAX_PLATFORMS);

    // 单窗可达时 sim-jump 自动挑选目标，上窗后 target=0 跳回地面。
    let win_rect = Rect::new(300, 850, 500, 180);
    let _ = control::handle(
        &mut app,
        control::parse(
            &json!({"cmd": "sim-windows", "windows": [{"id": 55, "pid": 12, "x": 300, "y": 850, "w": 500, "h": 180}]})
                .to_string(),
        )
        .unwrap(),
    );
    let auto = control::handle(&mut app, control::parse(r#"{"cmd":"sim-jump"}"#).unwrap());
    assert_eq!(auto["ok"], true, "{auto}");
    assert_eq!(auto["target_window"], 55);

    place_cat_on_window(&mut app, win_rect, MonoMs(1000));
    let down = control::handle(
        &mut app,
        control::parse(r#"{"cmd":"sim-jump","target":0}"#).unwrap(),
    );
    assert_eq!(down["ok"], true, "{down}");
    assert!(down["target_window"].is_null());
    assert_eq!(down["target_label"], "work_floor:0");
    assert_eq!(down["kind"], "down");
    assert_eq!(down["hops"], 1);
    assert!(down["land_x"].as_i64().unwrap() <= 266 || down["land_x"].as_i64().unwrap() >= 834);

    // 阶梯双窗时 sim-jump 指定高窗应返回 hops == 2。
    let (mut app2, _rx2) = super::super::super::app(monitors(), Point::new(120, 752), None);
    let _ = control::handle(
        &mut app2,
        control::parse(
            &json!({
                "cmd": "sim-windows",
                "windows": [
                    {"id": 62, "pid": 12, "x": 600, "y": 560, "w": 300, "h": 460},
                    {"id": 61, "pid": 12, "x": 300, "y": 800, "w": 260, "h": 220}
                ]
            })
            .to_string(),
        )
        .unwrap(),
    );
    let multi = control::handle(
        &mut app2,
        control::parse(r#"{"cmd":"sim-jump","target":62}"#).unwrap(),
    );
    assert_eq!(multi["ok"], true, "{multi}");
    assert_eq!(multi["hops"], 2, "{multi}");
    assert_eq!(multi["target_window"], 62);
    assert_eq!(multi["first_land_y"], 800);
    assert_eq!(multi["land_y"], 560);
}

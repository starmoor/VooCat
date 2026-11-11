//! 开箱第二幕「惊逃乱窜」真实猫物理不变量单元测试（速度上限、蓄力/奔跑/急刹/弹跳/落地阶段与零空中阴影）。

use super::*;
use crate::{
    onboard::{OnboardAct, OnboardState},
    pose::Pose,
    time::MonoMs,
};

#[test]
fn wide_hidpi_initial_dash_sprints_with_capped_speed_and_skids_to_stop() {
    let area = Rect::new(0, 0, 3456, 2090);
    let size = Point::new(384, 576);
    let scale = 2.0f32;
    let floor_y = area.bottom() - size.y;
    let (mut st, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area,
        size,
        MonoMs(0),
    );
    // 模拟在屏幕左侧进入第二幕，最远底角在右侧（距离 ~1600+ 物理 px），不应出现炮弹式超音速平射。
    let cursor = Some(Point::new(200, floor_y + 200));
    let mut prev_pos = st.cur_pos();
    let mut max_vx = 0.0f32;
    let mut saw_crouch = false;
    let mut saw_sprint = false;
    let mut saw_skid = false;
    let mut saw_skid_tilt_back = false;

    let mut t = 0u64;
    for _ in 0..220 {
        t += 16;
        st.tick(MonoMs(t), cursor, area, size, scale);
        let cur = st.cur_pos();
        let vx = (cur.x - prev_pos.x).abs() as f32 / 0.016;
        max_vx = max_vx.max(vx);
        prev_pos = cur;

        let pose = st.pose(&Pose::default());
        match st.flee.motion_view() {
            FleeMotionView::Crouch { .. } => {
                saw_crouch = true;
                assert!(pose.ground_alpha > 0.5);
            }
            FleeMotionView::Sprint { .. } => {
                saw_sprint = true;
                assert_eq!(cur.y, floor_y, "长距离奔跑应贴地不平飞");
                assert!(pose.ground_alpha > 0.5 && pose.landing_dust > 0.0);
            }
            FleeMotionView::Skid { .. } => {
                saw_skid = true;
                if pose.body_tilt < -1.0 {
                    saw_skid_tilt_back = true;
                }
                assert!(pose.ground_alpha > 0.5 && pose.landing_dust > 0.1);
            }
            _ => {}
        }
    }

    assert!(saw_crouch, "起跑前应经过蓄力阶段，不得静止瞬发");
    assert!(saw_sprint, "长距离逃往最远角应走贴地四足奔跑");
    assert!(saw_skid && saw_skid_tilt_back, "接近角落应出现后仰急刹滑停");
    assert!(
        max_vx <= 700.0 * scale,
        "任意单帧等效水平速度严禁超限：max_vx={max_vx} limit={}",
        700.0 * scale
    );
    assert_eq!(st.cur_pos().y, floor_y);
}

#[test]
fn dodge_hops_respect_speed_cap_zero_air_shadow_and_land_cushion() {
    let area = Rect::new(0, 0, 3456, 2090);
    let size = Point::new(384, 576);
    let scale = 2.0f32;
    let floor_y = area.bottom() - size.y;
    let (mut st, _) = OnboardState::new(
        OnboardAct::Flee,
        false,
        String::new(),
        String::new(),
        area,
        size,
        MonoMs(0),
    );
    // 先等初始奔跑与急刹停稳到角落。
    let mut t = 0u64;
    for _ in 0..240 {
        t += 16;
        st.tick(MonoMs(t), Some(Point::new(100, 100)), area, size, scale);
    }
    assert_eq!(st.flee.motion_view(), FleeMotionView::Idle);

    // 持续用光标追赶，驱动 4 次躲避并最终安抚。
    let mut prev_pos = st.cur_pos();
    let mut max_vx = 0.0f32;
    let mut saw_crouch = false;
    let mut saw_hop_ascend = false;
    let mut saw_hop_descend = false;
    let mut saw_land = false;
    let mut calmed = false;

    for _ in 0..500 {
        t += 16;
        let cur_before = st.cur_pos();
        let chase_cursor = Point::new(cur_before.x + size.x / 2, cur_before.y + size.y * 2 / 3);
        let step = st.tick(MonoMs(t), Some(chase_cursor), area, size, scale);
        let cur = st.cur_pos();
        let vx = (cur.x - prev_pos.x).abs() as f32 / 0.016;
        max_vx = max_vx.max(vx);
        prev_pos = cur;

        if st.act() == OnboardAct::Flee {
            let pose = st.pose(&Pose::default());
            match st.flee.motion_view() {
                FleeMotionView::Crouch { .. } => saw_crouch = true,
                FleeMotionView::Hop { climb, .. } => {
                    assert_eq!(pose.ground_alpha, 0.0, "弹跳滞空严禁地面影子");
                    assert_eq!(pose.landing_dust, 0.0, "弹跳滞空严禁扬尘");
                    assert_eq!(pose.dangle, 0.0, "弹跳滞空严禁松垮 dangle");
                    if climb > 0.25 {
                        saw_hop_ascend = true;
                    } else if climb < -0.25 {
                        saw_hop_descend = true;
                        assert!(pose.tail_lift >= 20.0, "下落应高举尾巴找平衡");
                        assert!(pose.leg_dx[0] > 8.0 && pose.leg_dx[2] < -8.0);
                    }
                }
                FleeMotionView::Land { .. } => {
                    saw_land = true;
                    assert!(pose.ground_alpha > 0.5);
                }
                _ => {}
            }
        }
        if step.entered_act == Some(OnboardAct::Calm) {
            calmed = true;
            break;
        }
    }

    assert!(saw_crouch, "躲避起跳前应有蓄力准备");
    assert!(
        saw_hop_ascend && saw_hop_descend,
        "躲避应有完整上升与下落平衡姿态"
    );
    assert!(saw_land, "躲避触地应有压扁缓冲阶段");
    assert!(
        max_vx <= 700.0 * scale,
        "躲避全过程单帧水平速度严禁超限：max_vx={max_vx} limit={}",
        700.0 * scale
    );
    assert_eq!(st.flee.dodges(), FLEE_MAX_DODGES);
    assert!(calmed, "4 次躲避跑累后靠近光标应能成功安抚");
    assert_eq!(st.cur_pos().y, floor_y);
}

//! 首次开箱重播模式、超时跳过、留用确认与第四幕呼叫天线姿势测试。

use super::{advance, area, size};
use crate::onboard::{
    BodyMode, IDLE_SKIP_MS, MonoMs, OnboardAct, OnboardInput, OnboardState, Pose,
};

#[test]
fn replay_mode_never_writes_configs_or_progress() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        true,
        "旧名字".into(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    let s = st.handle_input(
        OnboardInput::ConfirmName {
            name: "新名字".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(s.save_name.is_none());
    assert!(s.progress.is_none());

    advance(&mut st, 0, 1700, None);
    assert_eq!(st.act(), OnboardAct::Call);
    let s = st.handle_input(
        OnboardInput::CallPingResult {
            passed: true,
            ask_keep: false,
            line: "ok".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(!s.save_llm);
    assert!(s.progress.is_none());
}

#[test]
fn ask_keep_and_three_minute_idle_skip_work() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Nameplate,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    // 3 分钟无操作自动跳过取名。
    advance(&mut st, 0, IDLE_SKIP_MS, None);
    assert_eq!(st.speech(), Some("那……先叫我团子吧。"));
    assert!(st.ui_snapshot().hint.is_empty());
    advance(&mut st, IDLE_SKIP_MS, 1700, None);
    assert_eq!(st.act(), OnboardAct::Call);

    // 402/429 后选「先留着」保存配置。
    st.handle_input(OnboardInput::CallStart, None, area(), size());
    let s = st.handle_input(
        OnboardInput::CallPingResult {
            passed: false,
            ask_keep: true,
            line: "喵星电话卡欠费了".into(),
        },
        None,
        area(),
        size(),
    );
    assert!(!s.save_llm);
    assert!(st.ui_snapshot().call_ask_keep);

    let s = st.handle_input(OnboardInput::CallKeep, None, area(), size());
    assert!(s.save_llm);
    assert_eq!(st.speech(), Some("等充上话费再叫你"));
}

#[test]
fn call_act_raises_hind_antenna_and_drops_on_connect_or_skip() {
    let (mut st, _) = OnboardState::new(
        OnboardAct::Call,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    let idle_pose = st.pose(&Pose::default());
    assert_eq!(idle_pose.mode, BodyMode::Sit);
    assert!(idle_pose.hind_antenna > 0.85);
    assert!(idle_pose.head_dip > 0.6);
    assert!(idle_pose.tongue_out > 0.5);

    st.handle_input(OnboardInput::CallStart, None, area(), size());
    let busy_pose = st.pose(&Pose::default());
    assert_eq!(busy_pose.hind_antenna, 1.0);
    assert_eq!(busy_pose.eye_open, 0.0);
    assert!(busy_pose.tongue_out > 0.9);

    st.handle_input(
        OnboardInput::CallPingResult {
            passed: true,
            ask_keep: false,
            line: "通了".into(),
        },
        None,
        area(),
        size(),
    );
    let connected_pose = st.pose(&Pose::default());
    assert_eq!(connected_pose.hind_antenna, 0.0);
    assert_eq!(connected_pose.tongue_out, 0.0);
    assert!(connected_pose.pupil_scale > 1.1);
    assert!(connected_pose.blush > 0.8);

    let (mut st_skip, _) = OnboardState::new(
        OnboardAct::Call,
        false,
        String::new(),
        String::new(),
        area(),
        size(),
        MonoMs(0),
    );
    st_skip.handle_input(OnboardInput::CallSkip, None, area(), size());
    let skip_pose = st_skip.pose(&Pose::default());
    assert_eq!(skip_pose.hind_antenna, 0.0);
    assert_eq!(skip_pose.tongue_out, 0.0);
}

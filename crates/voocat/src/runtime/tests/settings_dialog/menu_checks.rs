//! 右键菜单默认与激活态文案、散步频率循环、快捷聊天入口顺序与番茄钟阶段展示测试。

use super::*;

#[test]
fn hides_care_actions_and_reflects_checkmarks() {
    use whisker_core::{event::WeatherKind, pomodoro::Pomodoro};

    let mut settings = crate::settings::AppSettings::default();
    let idle = Pomodoro::default().status(MonoMs(0));
    let default_items =
        menu::build_context_menu(&settings, &idle, menu::CompanionMenuState::default());
    for hidden in ["摸摸头", "喂食", "喂水", "玩一会儿", "给零食"] {
        assert!(
            default_items.iter().all(|(text, _)| !text.contains(hidden)),
            "验证期不应展示照顾项 {hidden}"
        );
    }
    for moved in ["眼神配合动作", "窗顶地形"] {
        assert!(
            default_items.iter().all(|(text, _)| !text.contains(moved)),
            "{moved} 已移至调试窗口，不应出现在右键菜单"
        );
    }
    assert_eq!(default_items[0].0, "免打扰（固定空白区）");
    assert!(default_items[1].0.starts_with("散步频率："));
    for (label, act) in [
        ("开始番茄钟（25/5）", menu::ContextAction::PomodoroStart),
        (
            "喝水歇眼闹钟（15 分钟）",
            menu::ContextAction::ToggleQuickTimer,
        ),
        ("今日回顾", menu::ContextAction::DailyReview),
        ("本周陪伴周报", menu::ContextAction::WeeklyRecap),
        ("逗猫模式（激光红点）", menu::ContextAction::ToggleLaser),
        ("钻纸箱躲猫猫", menu::ContextAction::TogglePeekBox),
        ("丢毛线球", menu::ContextAction::ToggleYarnBall),
        ("晒太阳打盹", menu::ContextAction::ToggleSunbath),
        ("猫抓板解压", menu::ContextAction::ToggleScratch),
        ("专注呼吸放松", menu::ContextAction::ToggleBreathingGuide),
        ("放置小猫窝", menu::ContextAction::ToggleNest),
        ("摆出小花盆", menu::ContextAction::ToggleDeskPlant),
        ("给小花盆浇水", menu::ContextAction::WaterDeskPlant),
        ("复位猫窝/水碗位置", menu::ContextAction::ResetProps),
        ("踩踩屏幕", menu::ContextAction::TriggerPawprints),
        ("桌面微天气：晴", menu::ContextAction::CycleWeather),
        ("小配饰：无", menu::ContextAction::CycleAccessory),
        ("气泡皮肤：云朵默认", menu::ContextAction::CycleBubbleSkin),
        ("深夜月光柔化", menu::ContextAction::ToggleMoonlightTint),
        ("伴随白噪音：关", menu::ContextAction::CycleAmbientSound),
        ("白噪音音量：中", menu::ContextAction::CycleAmbientVolume),
        (
            "专注自动伴随音",
            menu::ContextAction::ToggleAmbientFollowPomodoro,
        ),
        ("一起喝水打卡", menu::ContextAction::DrinkTogether),
        ("今日心情打卡", menu::ContextAction::CycleDailyMood),
        ("喂小鱼干", menu::ContextAction::FeedFish),
        ("喂猫条", menu::ContextAction::FeedTube),
        ("拍一张贴纸", menu::ContextAction::ExportSticker),
        ("今日便签…", menu::ContextAction::StickyNotes),
        ("我的猫咪…", menu::ContextAction::PetProfile),
    ] {
        assert!(
            default_items
                .iter()
                .any(|(t, a)| t == label && *a == Some(act)),
            "缺少右键菜单项：{label}"
        );
    }

    settings.do_not_disturb = true;
    settings.ambient_volume = 85;
    settings.ambient_follow_pomodoro = true;
    settings.accessory = "bowtie".into();
    settings.bubble_skin = "warm-note".into();
    settings.moonlight_tint = true;
    let flipped = menu::build_context_menu(
        &settings,
        &idle,
        menu::CompanionMenuState {
            laser_active: true,
            peek_box_active: true,
            yarn_active: true,
            sunbath_active: true,
            scratch_active: true,
            breathing_active: true,
            nest_placed: true,
            plant_active: true,
            plant_stage: whisker_core::world::PlantStage::Leafy,
            plant_waterings: 3,
            weather: WeatherKind::Rain,
            quick_timer_remaining_mins: Some(12),
            today_mood: Some(crate::usage_summary::DailyMood::Calm),
        },
    );
    assert_eq!(flipped[0].0, "[x] 免打扰（固定空白区）");
    for (label, act) in [
        (
            "取消喝水歇眼闹钟（剩 12 分钟）",
            menu::ContextAction::ToggleQuickTimer,
        ),
        ("[x] 逗猫模式（激光红点）", menu::ContextAction::ToggleLaser),
        ("[x] 钻纸箱躲猫猫", menu::ContextAction::TogglePeekBox),
        ("[x] 丢毛线球", menu::ContextAction::ToggleYarnBall),
        ("[x] 晒太阳打盹", menu::ContextAction::ToggleSunbath),
        ("[x] 猫抓板解压", menu::ContextAction::ToggleScratch),
        ("停止呼吸引导", menu::ContextAction::ToggleBreathingGuide),
        ("收回小猫窝", menu::ContextAction::ToggleNest),
        (
            "收起小花盆（葱郁猫草）",
            menu::ContextAction::ToggleDeskPlant,
        ),
        ("给小花盆浇水（3次）", menu::ContextAction::WaterDeskPlant),
        ("桌面微天气：细雨", menu::ContextAction::CycleWeather),
        ("小配饰：酒红领结", menu::ContextAction::CycleAccessory),
        ("气泡皮肤：暖杏便签", menu::ContextAction::CycleBubbleSkin),
        ("[x] 深夜月光柔化", menu::ContextAction::ToggleMoonlightTint),
        ("白噪音音量：高", menu::ContextAction::CycleAmbientVolume),
        (
            "[x] 专注自动伴随音",
            menu::ContextAction::ToggleAmbientFollowPomodoro,
        ),
        ("今日心情：😌 平静", menu::ContextAction::CycleDailyMood),
    ] {
        assert!(
            flipped.iter().any(|(t, a)| t == label && *a == Some(act)),
            "缺少激活态菜单项：{label}"
        );
    }
}

#[test]
fn cycles_wander_frequency_in_order() {
    use whisker_core::behavior::WanderFrequency;
    assert_eq!(
        menu::next_wander(WanderFrequency::Rare),
        WanderFrequency::Normal
    );
    assert_eq!(
        menu::next_wander(WanderFrequency::Normal),
        WanderFrequency::Off
    );
    assert_eq!(
        menu::next_wander(WanderFrequency::Off),
        WanderFrequency::Rare
    );
}

#[test]
fn includes_quick_chat_before_debug_panel() {
    use whisker_core::pomodoro::Pomodoro;
    let idle = Pomodoro::default().status(MonoMs(0));
    let items = menu::build_context_menu(
        &crate::settings::AppSettings::default(),
        &idle,
        menu::CompanionMenuState::default(),
    );
    let chat_idx = items
        .iter()
        .position(|(label, act)| label == "聊一句…" && *act == Some(menu::ContextAction::QuickChat))
        .expect("右键菜单应包含快捷聊天入口");
    let debug_idx = items
        .iter()
        .position(|(label, _)| label == "调试面板…")
        .expect("右键菜单应包含调试面板入口");
    assert_eq!(chat_idx + 1, debug_idx);
}

#[test]
fn pomodoro_menu_tracks_custom_durations_and_active_phases() {
    use whisker_core::pomodoro::{Pomodoro, PomodoroConfig};

    let settings = crate::settings::AppSettings {
        pomodoro_focus_mins: 45,
        pomodoro_break_mins: 10,
        ..crate::settings::AppSettings::default()
    };
    let mut pomo = Pomodoro::default();
    let idle_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(0)),
        menu::CompanionMenuState::default(),
    );
    assert!(idle_items.iter().any(|(t, _)| t == "开始番茄钟（45/10）"));

    pomo.start(PomodoroConfig::new(25, 5), MonoMs(0));
    let focus_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(48_000)),
        menu::CompanionMenuState::default(),
    );
    assert!(
        focus_items
            .iter()
            .any(|(t, a)| t == "番茄钟：专注中 24:12" && a.is_none())
    );
    assert!(
        focus_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroPause))
    );
    assert!(
        focus_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroSkip))
    );
    assert!(
        focus_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroStop))
    );

    assert!(pomo.pause(MonoMs(48_000)));
    let paused_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(90_000)),
        menu::CompanionMenuState::default(),
    );
    assert!(
        paused_items
            .iter()
            .any(|(t, _)| t == "番茄钟：已暂停 24:12")
    );
    assert!(
        paused_items
            .iter()
            .any(|(_, a)| *a == Some(menu::ContextAction::PomodoroResume))
    );

    assert!(pomo.skip(MonoMs(90_000)).is_some());
    let break_items = menu::build_context_menu(
        &settings,
        &pomo.status(MonoMs(100_000)),
        menu::CompanionMenuState::default(),
    );
    assert!(break_items.iter().any(|(t, _)| t == "番茄钟：休息中 04:50"));
}

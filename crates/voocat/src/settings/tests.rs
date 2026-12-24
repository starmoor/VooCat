//! 应用设置持久化、默认值回退、损坏隔离与 `apply_patch` 单元测试。
//! 子模块导航：扩展字段与环境变量测试 `extras`，Mod 启停测试 `mods`，补丁持久化测试 `patch`，提醒启停与清理测试 `reminders`，主题预设测试 `theme`。

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use whisker_platform::headless::HeadlessPlatform;
use whisker_platform::settings::NewReminder;

struct FakeAutostartPlatform {
    inner: HeadlessPlatform,
    autostart: AtomicBool,
}

impl FakeAutostartPlatform {
    fn new(initial: bool) -> Self {
        Self {
            inner: HeadlessPlatform,
            autostart: AtomicBool::new(initial),
        }
    }
}

impl Platform for FakeAutostartPlatform {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
        self.inner.session()
    }
    fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
        self.inner.memory()
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        self.inner.local_offset_secs(unix)
    }
    fn monitors(&self) -> io::Result<Vec<whisker_platform::info::Monitor>> {
        self.inner.monitors()
    }
    fn cursor_pos(&self) -> io::Result<whisker_core::geom::Point> {
        self.inner.cursor_pos()
    }
    fn open_surface(
        &self,
        pos: whisker_core::geom::Point,
        size: whisker_core::geom::Point,
    ) -> io::Result<Box<dyn whisker_platform::surface::Surface>> {
        self.inner.open_surface(pos, size)
    }
    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        self.inner.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        self.inner.control_request(id, line)
    }
    fn capture_region(
        &self,
        region: whisker_core::geom::Rect,
    ) -> io::Result<whisker_render::frame::Frame> {
        self.inner.capture_region(region)
    }
    fn left_button_down(&self) -> io::Result<bool> {
        self.inner.left_button_down()
    }
    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        self.inner.foreground()
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        self.inner.focused_is_password()
    }
    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        self.inner.visible_windows()
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        self.inner.last_input_ms()
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        self.inner.boot_time()
    }
    fn try_lock(
        &self,
        name: &str,
    ) -> io::Result<Option<Box<dyn whisker_platform::platform::NamedLock>>> {
        self.inner.try_lock(name)
    }
    fn autostart_status(&self) -> io::Result<bool> {
        Ok(self.autostart.load(Ordering::Relaxed))
    }
    fn set_autostart(&self, enabled: bool) -> io::Result<()> {
        self.autostart.store(enabled, Ordering::Relaxed);
        Ok(())
    }
}

fn temp_dirs(tag: &str) -> AppDirs {
    let dir = std::env::temp_dir().join(format!("voocat-settings-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dirs = AppDirs { home: dir };
    dirs.ensure().unwrap();
    dirs
}

#[test]
fn settings_round_trip_and_validation() {
    let dirs = temp_dirs("rt");
    let defaults = load(&dirs).unwrap();
    assert_eq!(defaults, AppSettings::default());
    assert_eq!(defaults.effective_volume(), 80);

    let updated = AppSettings {
        volume: 35,
        muted: true,
        wander: WanderFrequency::Off,
        window_terrain: false,
        do_not_disturb: true,
        gaze_mode: GazeMode::Cursor,
        shadow_style: ShadowStyleSetting::NeutralHalo,
        pet_scale_pct: 125,
        pomodoro_focus_mins: 50,
        pomodoro_break_mins: 10,
        personality_clinginess: 78,
        personality_tsundere: 15,
        personality_chattiness: 88,
        ambient_sound: AmbientSoundSetting::Rain,
        ambient_volume: 85,
        ambient_follow_pomodoro: true,
        off_work_hhmm: Some("18:30".into()),
        bedtime_hhmm: Some("23:30".into()),
        accessory: "straw-hat".into(),
        accessories: vec!["straw-hat".into()],
        bubble_skin: "starlight".into(),
        moonlight_tint: true,
        ui_theme: "warm-paper".into(),
        weather_mode: WeatherModeSetting::Manual,
        weather_manual: WeatherKind::Rain,
        weather_city: "Shanghai".into(),
        show_debug_menu: true,
    };
    assert_eq!(updated.effective_volume(), 0);
    save(&dirs, &updated).unwrap();
    assert_eq!(load(&dirs).unwrap(), updated);

    // 旧版 settings.toml 缺少新字段时应兼容默认值（含番茄钟 25/5、性格倾向 50/30/50、微天气 off 与调试菜单隐藏）。
    std::fs::write(path(&dirs), "volume = 50\nmuted = false\n").unwrap();
    let legacy = load(&dirs).unwrap();
    assert_eq!(legacy.wander, WanderFrequency::Rare);
    assert!(legacy.window_terrain);
    assert!(!legacy.do_not_disturb);
    assert_eq!(legacy.gaze_mode, GazeMode::Action);
    assert_eq!(legacy.pomodoro_focus_mins, 25);
    assert_eq!(legacy.pomodoro_break_mins, 5);
    assert_eq!(legacy.personality_clinginess, 50);
    assert_eq!(legacy.personality_tsundere, 30);
    assert_eq!(legacy.personality_chattiness, 50);
    assert_eq!(legacy.ambient_sound, AmbientSoundSetting::Off);
    assert_eq!(legacy.ambient_volume, DEFAULT_AMBIENT_VOLUME);
    assert!(!legacy.ambient_follow_pomodoro);
    assert_eq!(legacy.off_work_hhmm, None);
    assert_eq!(legacy.accessory, DEFAULT_ACCESSORY);
    assert_eq!(legacy.accessory_kind(), whisker_render::AccessoryKind::None);
    assert_eq!(legacy.bubble_skin, DEFAULT_BUBBLE_SKIN);
    assert_eq!(
        legacy.bubble_skin_kind(),
        whisker_render::BubbleSkin::Default
    );
    assert!(!legacy.moonlight_tint);
    assert_eq!(legacy.ui_theme, DEFAULT_UI_THEME);
    assert_eq!(legacy.weather_mode, WeatherModeSetting::Off);
    assert_eq!(legacy.weather_manual, WeatherKind::Clear);
    assert_eq!(legacy.weather_city, "");
    assert!(!legacy.show_debug_menu);

    // weather_city 读写时应去首尾空白并截断至 80 字符。
    let long_city = format!("  {}  ", "城".repeat(95));
    save(
        &dirs,
        &AppSettings {
            weather_mode: WeatherModeSetting::LiveSync,
            weather_city: long_city,
            ..AppSettings::default()
        },
    )
    .unwrap();
    let city_reloaded = load(&dirs).unwrap();
    assert_eq!(city_reloaded.weather_mode, WeatherModeSetting::LiveSync);
    assert_eq!(city_reloaded.weather_city.chars().count(), 80);
    assert_eq!(city_reloaded.weather_city, "城".repeat(80));

    // 超界番茄钟时长与性格倾向数值在读盘与落盘时均安全钳制。
    std::fs::write(
        path(&dirs),
        "pomodoro_focus_mins = 0\npomodoro_break_mins = 999\npersonality_clinginess = 180\npersonality_tsundere = 250\npersonality_chattiness = 120\n",
    )
    .unwrap();
    let clamped = load(&dirs).unwrap();
    assert_eq!(clamped.pomodoro_focus_mins, 1);
    assert_eq!(clamped.pomodoro_break_mins, 180);
    assert_eq!(clamped.personality_clinginess, 100);
    assert_eq!(clamped.personality_tsundere, 100);
    assert_eq!(clamped.personality_chattiness, 100);
    save(
        &dirs,
        &AppSettings {
            pomodoro_focus_mins: 300,
            pomodoro_break_mins: 0,
            personality_clinginess: 140,
            personality_tsundere: 105,
            personality_chattiness: 200,
            ..AppSettings::default()
        },
    )
    .unwrap();
    let reloaded = load(&dirs).unwrap();
    assert_eq!(reloaded.pomodoro_focus_mins, 180);
    assert_eq!(reloaded.pomodoro_break_mins, 1);
    assert_eq!(reloaded.personality_clinginess, 100);
    assert_eq!(reloaded.personality_tsundere, 100);
    assert_eq!(reloaded.personality_chattiness, 100);

    // 非法 wander / gaze_mode / ambient_sound 值应报错。
    std::fs::write(path(&dirs), "wander = \"fast\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    std::fs::write(path(&dirs), "gaze_mode = \"weird\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    std::fs::write(path(&dirs), "ambient_sound = \"thunder\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);

    // 伴随白噪音音量钳制到 10..=100，off_work_hhmm 严格校验 HH:MM。
    std::fs::write(
        path(&dirs),
        "ambient_volume = 3\noff_work_hhmm = \"18:00\"\n",
    )
    .unwrap();
    let r104 = load(&dirs).unwrap();
    assert_eq!(r104.ambient_volume, 10);
    assert_eq!(r104.off_work_hhmm.as_deref(), Some("18:00"));

    std::fs::write(path(&dirs), "ambient_volume = 250\n").unwrap();
    assert_eq!(load(&dirs).unwrap().ambient_volume, 100);

    std::fs::write(path(&dirs), "off_work_hhmm = \"25:00\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    std::fs::write(path(&dirs), "off_work_hhmm = \"9:30\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);

    let bad_off_work = AppSettings {
        off_work_hhmm: Some("18:60".into()),
        ..AppSettings::default()
    };
    assert_eq!(
        save(&dirs, &bad_off_work).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    // 旧版单值 accessory 自动迁移为 accessories 列表，且多槽位 accessories 列表支持混搭回环。
    std::fs::write(path(&dirs), "accessory = \"scarf\"\n").unwrap();
    let migrated = load(&dirs).unwrap();
    assert_eq!(migrated.accessory, "scarf");
    assert_eq!(migrated.accessories, vec!["scarf"]);

    std::fs::write(
        path(&dirs),
        "accessories = [\"straw-hat\", \"scarf\", \"glasses\"]\n",
    )
    .unwrap();
    let multi = load(&dirs).unwrap();
    assert_eq!(multi.accessories, vec!["scarf", "straw-hat", "glasses"]);
    assert_eq!(multi.accessory, "scarf,straw-hat,glasses");

    // 非法 accessory / accessories 值在读盘与落盘时均严格报错。
    std::fs::write(path(&dirs), "accessory = \"crown\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    std::fs::write(path(&dirs), "accessories = [\"scarf\", \"crown\"]\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let bad_acc = AppSettings {
        accessory: "crown".into(),
        ..AppSettings::default()
    };
    assert_eq!(
        save(&dirs, &bad_acc).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    // 非法 bubble_skin 值在读盘与落盘时均严格报错。
    std::fs::write(path(&dirs), "bubble_skin = \"neon\"\n").unwrap();
    assert_eq!(load(&dirs).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let bad_skin = AppSettings {
        bubble_skin: "neon".into(),
        ..AppSettings::default()
    };
    assert_eq!(
        save(&dirs, &bad_skin).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    let bad = AppSettings {
        volume: 101,
        ..AppSettings::default()
    };
    assert_eq!(
        save(&dirs, &bad).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    let _ = std::fs::remove_dir_all(&dirs.home);
}

mod extras;
mod mods;
mod patch;
mod reminders;
mod theme;

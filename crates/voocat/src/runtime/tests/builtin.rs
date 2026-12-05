//! 默认台词这部分的测试：内置 mod 接上后猫按原因说话，停掉它猫就只剩动作，用户能用自己的版本盖掉它。
//! 配色包也在这里：mod 交的配色换到猫身上，写错了不用但 mod 照常用。
//! 子模块导航：内置台词与原因覆盖测试 `lines`、配色包与昼夜语气测试 `look_and_phase`。

use whisker_core::{
    effect::Effect,
    event::Event,
    perceive::Lifecycle,
    time::{MonoMs, UnixMs},
};

use super::*;
use crate::runtime::mods::Mods;

pub(super) fn write_mod(root: &std::path::Path, id: &str, manifest: &str, init: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}"),
    )
    .unwrap();
    std::fs::write(dir.join("init.lua"), init).unwrap();
}

pub(super) fn mods_dir(tag: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "voocat-builtin-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// 把实例的本地时刻钉在 `secs`。headless 平台的时区是 UTC，偏移按此刻的 UTC 时刻反推。
fn pin_local(app: &mut App, secs: u32) {
    let (_, now) = local_parts(app.clock.unix(), 0);
    let offset = ((i64::from(secs) - i64::from(now.0)).rem_euclid(86_400)) as i32;
    app.clock_override = Some((offset, MonoMs(u64::MAX)));
}

fn instance(mods: Mods) -> (App, Receiver<ControlRequest>) {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.mods = mods;
    app.sync_mod_context();
    app.apply_mod_look();
    (app, rx)
}

pub(super) fn with_bundled() -> (App, Receiver<ControlRequest>) {
    let clock = Clock::new();
    let mods = Mods::bundled_only(&clock);
    let (mut app, rx) = instance(mods);
    app.clock = clock;
    (app, rx)
}

/// 按 `root` 里现在的 mod 起一个实例，时钟与 mod 登记时用的是同一个。
pub(super) fn instance_from(root: &std::path::Path) -> (App, Receiver<ControlRequest>) {
    let clock = Clock::new();
    let (mods, reports) = Mods::load(root.to_path_buf(), &clock);
    assert!(reports.iter().all(|report| report.ok), "{reports:?}");
    let (mut app, rx) = instance(mods);
    app.clock = clock;
    (app, rx)
}

/// 上一句的气泡还挂着几秒，量下一句之前先收掉。
pub(super) fn clear_bubble(app: &mut App) {
    app.world.say("", MonoMs(0), 0);
}

/// 12:30 解锁，90 分钟前锁的屏。信号要等下一拍心思看过才轮得到说话。
fn back_at_lunch(app: &mut App, rx: &Receiver<ControlRequest>) {
    pin_local(app, 12 * 3600 + 1800);
    let now = app.clock.unix();
    app.feed(vec![Event::Lifecycle {
        what: Lifecycle::Lock,
        now: UnixMs(now.0 - 90 * 60_000),
    }])
    .unwrap();
    app.feed(vec![Event::Lifecycle {
        what: Lifecycle::Unlock,
        now,
    }])
    .unwrap();
    let mut last_tick = None;
    app.step(rx, &mut last_tick).unwrap();
}

/// 实例起来之后第 `elapsed_ms` 毫秒的一拍，主人一直在。墙钟与单调时钟一起往前拨。
fn tick_after(app: &mut App, elapsed_ms: u64) -> Vec<Effect> {
    let mono = MonoMs(elapsed_ms);
    let now = UnixMs(app.clock.unix().0 + elapsed_ms);
    let effects = app.world.handle(Event::Observe {
        now,
        mono,
        idle_ms: 0,
        offset_secs: app.local_offset(mono),
    });
    for effect in &effects {
        app.execute(effect.clone()).unwrap();
    }
    effects
}

/// 走到喝水提醒到点：先一拍让心思起算，再走到一个间隔之后。
fn reach_water_reminder(app: &mut App) {
    tick_after(app, 60_000);
    tick_after(app, 60_000 + 56 * 60_000);
}

const LUNCH_LINES: &[&str] = &[
    "刚刚是吃饭去了吗？中午吃了什么呀？",
    "回来啦！午饭吃了什么好吃的？",
    "午饭吃饱了吗？我闻着有点香呢。",
];
const WATER_LINES: &[&str] = &[
    "主人，喝口水吧～",
    "该喝水啦，我去把碗也添上。",
    "喝口水，顺便让眼睛休息一下。",
];
const PET_LINES: &[&str] = &["呼噜呼噜～", "再摸一会儿嘛。", "最喜欢主人了。"];

mod lines;
mod look_and_phase;

//! 多实例传感器中枢选举、故障接任与同伴发现的单元测试。

use super::*;

/// 带共享命名锁的假平台，用来验证传感器中枢退出后的自动选举与接任。
struct SharedLockPlatform {
    held: Arc<AtomicBool>,
}

struct SharedLockGuard(Arc<AtomicBool>);

impl NamedLock for SharedLockGuard {}

impl Drop for SharedLockGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Platform for SharedLockPlatform {
    fn name(&self) -> &'static str {
        "shared-lock-test"
    }
    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        HeadlessPlatform.monitors()
    }
    fn cursor_pos(&self) -> io::Result<Point> {
        HeadlessPlatform.cursor_pos()
    }
    fn left_button_down(&self) -> io::Result<bool> {
        HeadlessPlatform.left_button_down()
    }
    fn session(&self) -> io::Result<whisker_platform::info::SessionInfo> {
        HeadlessPlatform.session()
    }
    fn memory(&self) -> io::Result<whisker_platform::info::MemoryInfo> {
        HeadlessPlatform.memory()
    }
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>> {
        HeadlessPlatform.open_surface(pos, size)
    }
    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        HeadlessPlatform.open_control(id)
    }
    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        HeadlessPlatform.control_request(id, line)
    }
    fn local_offset_secs(&self, unix: whisker_core::time::UnixMs) -> i32 {
        HeadlessPlatform.local_offset_secs(unix)
    }
    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        HeadlessPlatform.foreground()
    }
    fn focused_is_password(&self) -> io::Result<bool> {
        HeadlessPlatform.focused_is_password()
    }
    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        HeadlessPlatform.visible_windows()
    }
    fn last_input_ms(&self) -> io::Result<u64> {
        HeadlessPlatform.last_input_ms()
    }
    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        HeadlessPlatform.boot_time()
    }
    fn capture_region(&self, region: Rect) -> io::Result<Frame> {
        HeadlessPlatform.capture_region(region)
    }
    fn try_lock(&self, _name: &str) -> io::Result<Option<Box<dyn NamedLock>>> {
        if self
            .held
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Ok(Some(Box::new(SharedLockGuard(Arc::clone(&self.held)))))
        } else {
            Ok(None)
        }
    }
}

#[test]
fn hub_failover_elects_standby_instance_and_resumes_usage_logging() {
    let dir = std::env::temp_dir().join(format!("voocat-hub-failover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let held = Arc::new(AtomicBool::new(false));
    let platform: Arc<dyn Platform> = Arc::new(SharedLockPlatform {
        held: Arc::clone(&held),
    });

    let (mut hub_a, _rx_a) = app(monitors(), Point::new(0, 0), None);
    hub_a.id = "cat-a".into();
    hub_a.dirs = AppDirs { home: dir.clone() };
    hub_a.platform = Arc::clone(&platform);
    assert!(hub_a.try_become_hub(false));
    assert!(hub_a.usage_lock.is_some());

    let (mut standby_b, rx_b) = app(monitors(), Point::new(400, 0), None);
    standby_b.id = "cat-b".into();
    standby_b.dirs = AppDirs { home: dir.clone() };
    standby_b.platform = Arc::clone(&platform);
    assert!(!standby_b.try_become_hub(false));
    assert!(standby_b.usage_lock.is_none());

    // 主实例退出并放锁，备实例过一个选举周期后自动接任中枢。
    drop(hub_a);
    assert!(!held.load(Ordering::Acquire));

    standby_b.clock = standby_b.clock.clone().aged(MonoMs(HUB_ELECT_MS + 100));
    let mut last_tick = None;
    standby_b.step(&rx_b, &mut last_tick).unwrap();
    assert!(standby_b.usage_lock.is_some(), "中枢退出后备实例应自动接任");
    assert!(standby_b.usage_log.is_some());
    assert_eq!(status::status(&standby_b)["perception"]["usage_hub"], true);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_instances_discover_each_other_and_peer_ping_works() {
    let dir = std::env::temp_dir().join(format!("voocat-two-cats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let (mut cat_a, rx_a) = app(monitors(), Point::new(100, 752), None);
    cat_a.id = "cat-a".into();
    cat_a.dirs = AppDirs { home: dir.clone() };

    let (mut cat_b, rx_b) = app(monitors(), Point::new(600, 752), None);
    cat_b.id = "cat-b".into();
    cat_b.dirs = AppDirs { home: dir.clone() };

    let mut tick_a = None;
    let mut tick_b = None;
    // cat-a 先写入心跳，cat-b 随后步进即可看到 cat-a；再推一个同步周期，cat-a 也看到 cat-b。
    cat_a.step(&rx_a, &mut tick_a).unwrap();
    cat_b.step(&rx_b, &mut tick_b).unwrap();
    assert_eq!(cat_b.world.peers().len(), 1);
    assert_eq!(cat_b.world.peers()[0].id, "cat-a");

    cat_a.clock = cat_a
        .clock
        .clone()
        .aged(MonoMs(crate::runtime::peers::PEER_SYNC_MS + 50));
    cat_a.step(&rx_a, &mut tick_a).unwrap();
    assert_eq!(cat_a.world.peers().len(), 1);
    assert_eq!(cat_a.world.peers()[0].id, "cat-b");
    assert_eq!(status::status(&cat_a)["peers"][0]["id"], "cat-b");

    // 通过控制管道的 peer-ping 也能直接通告同伴。
    let parsed = control::parse(r#"{"cmd":"peer-ping","id":"cat-c","x":900,"y":752}"#).unwrap();
    let reply = control::handle(&mut cat_a, parsed);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["peers"], 2);

    let _ = std::fs::remove_dir_all(&dir);
}

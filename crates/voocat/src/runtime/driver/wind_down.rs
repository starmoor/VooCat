//! 定时收尾陪伴模式（午间小憩 / 晚安仪式，ID-81）的运行时驱动与菜单交互辅助。

use std::io;

use whisker_core::{
    event::Event,
    time::MonoMs,
    world::{WindDownKind, WindDownStatus},
};

use super::App;

impl App {
    /// 查询当前是否正在进行「午间小憩」或「晚安仪式」。
    pub(in crate::runtime) fn is_wind_down_active(&self, now: MonoMs) -> bool {
        self.world.wind_down_status(now).is_active()
    }

    /// 触发指定种类的定时收尾仪式（默认 3 分钟，交由内核执行静默红线与归巢逻辑）。
    pub(in crate::runtime) fn start_wind_down(
        &mut self,
        kind: WindDownKind,
        duration_ms: Option<u64>,
        now: MonoMs,
    ) -> io::Result<()> {
        self.feed(vec![Event::StartWindDown { kind, duration_ms }])?;
        self.sync_ambient_audio();
        let status = self.world.wind_down_status(now);
        self.logger.info(
            "wind_down",
            &format!("已触发 {}，当前状态={status:?}", kind.label()),
        );
        Ok(())
    }

    /// 提前结束或取消当前收尾仪式，并恢复环境音联动。
    pub(in crate::runtime) fn cancel_wind_down(&mut self, now: MonoMs) -> io::Result<()> {
        let prev = self.world.wind_down_status(now);
        self.feed(vec![Event::CancelWindDown])?;
        self.sync_ambient_audio();
        if let WindDownStatus::Counting { kind, .. } | WindDownStatus::Resting { kind } = prev {
            self.say_menu_note(format!("已结束{}", kind.label()), now, 2200);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use whisker_core::{
        effect::Effect,
        event::Event,
        geom::{Point, Rect},
        time::MonoMs,
        world::{WIND_DOWN_DEFAULT_MS, WindDownKind, WindDownStatus, World},
    };

    #[test]
    fn wind_down_event_flow_covers_start_countdown_rest_and_cancel() {
        let mut w = World::new(
            Point::new(0, 792),
            Point::new(192, 288),
            Rect::new(0, 0, 1920, 1080),
            99,
        );
        let start_fx = w.handle(Event::StartWindDown {
            kind: WindDownKind::Goodnight,
            duration_ms: None,
        });
        assert!(start_fx.iter().any(|e| matches!(e, Effect::Present)));
        assert_eq!(
            w.wind_down_status(MonoMs(0)),
            WindDownStatus::Counting {
                kind: WindDownKind::Goodnight,
                remaining_ms: WIND_DOWN_DEFAULT_MS,
                total_ms: WIND_DOWN_DEFAULT_MS,
            }
        );

        let _ = w.handle(Event::Tick {
            now: MonoMs(WIND_DOWN_DEFAULT_MS),
        });
        assert_eq!(
            w.wind_down_status(MonoMs(WIND_DOWN_DEFAULT_MS)),
            WindDownStatus::Resting {
                kind: WindDownKind::Goodnight
            }
        );

        let _ = w.handle(Event::CancelWindDown);
        assert_eq!(
            w.wind_down_status(MonoMs(WIND_DOWN_DEFAULT_MS + 100)),
            WindDownStatus::Idle
        );
    }
}

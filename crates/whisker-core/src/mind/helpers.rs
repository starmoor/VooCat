//! 心思层的发言构造、冷静期与需求催促辅助函数及时间窗判断。

use super::{BEG_EVERY_MS, MIN_GAP_MS, Mind, MindContext, Reason, Say, UnixMs, WATER_EVERY_MS};

impl Mind {
    /// 说一句不带动作的话，并记下说话的时刻。
    pub(super) fn plain(&mut self, text: &str, ms: u64, now: UnixMs, reason: Reason) -> Say {
        self.last_said = Some(now);
        Say {
            text: text.to_string(),
            ms,
            with: None,
            reason,
        }
    }

    pub(super) fn water_due(&self, now: UnixMs) -> bool {
        match self.water_mark {
            None => true,
            Some(mark) => now.0.saturating_sub(mark.0) >= WATER_EVERY_MS,
        }
    }

    pub(super) fn greet_morning(&mut self, ctx: &MindContext) -> Option<Say> {
        self.morning_done = Some(ctx.day);
        self.last_said = Some(ctx.now);
        Some(Say {
            text: String::new(),
            ms: 5000,
            with: None,
            reason: Reason::Morning,
        })
    }

    /// 猫自己的需要：饿了渴了找人。比冷静期优先，但自己也有间隔。
    pub(super) fn begging(&mut self, ctx: &MindContext) -> Option<Say> {
        let needs = ctx.needs;
        let reason = if needs.hunger >= 70.0 {
            Reason::Hungry
        } else if needs.thirst >= 75.0 {
            Reason::Thirsty
        } else {
            return None;
        };
        let due = self
            .last_beg
            .map(|at| ctx.now.0.saturating_sub(at.0) >= BEG_EVERY_MS)
            .unwrap_or(true);
        if !due {
            return None;
        }
        self.last_beg = Some(ctx.now);
        self.last_said = Some(ctx.now);
        Some(Say {
            text: String::new(),
            ms: 5000,
            with: None,
            reason,
        })
    }

    pub(super) fn on_cooldown(&self, now: UnixMs) -> bool {
        self.last_said
            .is_some_and(|at| now.0.saturating_sub(at.0) < MIN_GAP_MS)
    }
}

pub(super) fn in_window(secs: u32, window: (u32, u32)) -> bool {
    if window.0 == window.1 {
        return true;
    }
    if window.0 < window.1 {
        (window.0..window.1).contains(&secs)
    } else {
        secs >= window.0 || secs < window.1
    }
}

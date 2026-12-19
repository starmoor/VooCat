//! 下班 / 午休准点催收工作息守护纯逻辑判定器（ID-67）：严格校验 `HH:MM`，每日到点后 30 分钟窗口内仅触发一次温柔猫味提醒，严守静默门控。

use whisker_core::time::LocalDay;

/// 到点后的有效触发窗口长度（分钟），含边界（`[target, target + 30]`）。
pub const OFF_WORK_WINDOW_MINS: u16 = 30;

/// 严格校验 `HH:MM`（5 位 ASCII，`00:00..=23:59`），合法则返回 `(hour, minute)`。
pub fn parse_hhmm(raw: &str) -> Option<(u8, u8)> {
    let bytes = raw.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    if !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
    {
        return None;
    }
    let hour = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let minute = (bytes[3] - b'0') * 10 + (bytes[4] - b'0');
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

/// 去除首尾空白并按严格 `HH:MM` 格式校验规范化。
pub fn normalize_hhmm(raw: &str) -> Option<String> {
    let (h, m) = parse_hhmm(raw.trim())?;
    Some(format!("{h:02}:{m:02}"))
}

/// 下班/午休催收工静默门控快照：全屏、密码框或免打扰任一激活时均不打扰用户。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OffWorkGate {
    pub fullscreen: bool,
    pub password_focus: bool,
    pub do_not_disturb: bool,
}

impl OffWorkGate {
    pub const fn is_silent(self) -> bool {
        self.fullscreen || self.password_focus || self.do_not_disturb
    }
}

/// 每日单次触发的下班 / 午休催收工判定器。
#[derive(Debug, Default)]
pub struct OffWorkGuard {
    last_triggered_day: Option<LocalDay>,
}

impl OffWorkGuard {
    pub const fn new() -> Self {
        Self {
            last_triggered_day: None,
        }
    }

    /// 评估当前本地日期与时分是否命中催收工窗口；满足条件时记录当日已触发并返回温柔猫味台词。
    pub fn check(
        &mut self,
        target_hhmm: Option<&str>,
        day: LocalDay,
        hour: u8,
        minute: u8,
        gate: OffWorkGate,
    ) -> Option<&'static str> {
        if gate.is_silent() || hour > 23 || minute > 59 {
            return None;
        }
        if self.last_triggered_day == Some(day) {
            return None;
        }
        let (target_h, target_m) = parse_hhmm(target_hhmm?.trim())?;
        let now_mins = u16::from(hour) * 60 + u16::from(minute);
        let target_mins = u16::from(target_h) * 60 + u16::from(target_m);
        let window_end = target_mins.saturating_add(OFF_WORK_WINDOW_MINS);
        if now_mins < target_mins || now_mins > window_end {
            return None;
        }
        self.last_triggered_day = Some(day);
        if (11 * 60 + 30..=13 * 60 + 30).contains(&target_mins) {
            Some("午休时间到啦，先歇一会儿、伸个懒腰再继续吧～")
        } else {
            Some("到点下班啦，记得保存收工，今天也辛苦啦～")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_normalize_hhmm_enforce_strict_format() {
        assert_eq!(parse_hhmm("00:00"), Some((0, 0)));
        assert_eq!(parse_hhmm("12:30"), Some((12, 30)));
        assert_eq!(parse_hhmm("18:00"), Some((18, 0)));
        assert_eq!(parse_hhmm("23:59"), Some((23, 59)));
        assert_eq!(normalize_hhmm(" 18:30 "), Some("18:30".to_string()));

        for bad in [
            "", "9:00", "18:5", "24:00", "18:60", "18-00", "ab:cd", "18:00:00",
        ] {
            assert_eq!(parse_hhmm(bad), None, "非法时间字符串不应通过：{bad:?}");
            assert_eq!(normalize_hhmm(bad), None);
        }
    }

    #[test]
    fn off_work_guard_triggers_once_per_day_and_respects_window_and_gates() {
        let mut guard = OffWorkGuard::new();
        let day1 = LocalDay(20_000);
        let day2 = LocalDay(20_001);
        let open = OffWorkGate::default();

        // 未到点与超时窗口外不触发。
        assert_eq!(guard.check(Some("18:00"), day1, 17, 59, open), None);
        assert_eq!(guard.check(Some("18:00"), day1, 18, 31, open), None);
        assert_eq!(guard.check(None, day1, 18, 0, open), None);
        assert_eq!(guard.check(Some("bad"), day1, 18, 0, open), None);

        // 全屏、密码框、免打扰任一激活时静默拦截，且不消耗当日额度。
        for blocked in [
            OffWorkGate {
                fullscreen: true,
                ..Default::default()
            },
            OffWorkGate {
                password_focus: true,
                ..Default::default()
            },
            OffWorkGate {
                do_not_disturb: true,
                ..Default::default()
            },
        ] {
            assert_eq!(guard.check(Some("18:00"), day1, 18, 5, blocked), None);
        }

        // 退出静默门控后，在 30 分钟窗口内顺利触发一次；当日后续再查不重复触发。
        let line = guard
            .check(Some("18:00"), day1, 18, 10, open)
            .expect("窗口内应触发下班催收工提醒");
        assert!(line.contains("下班"), "文案异常：{line}");
        assert_eq!(guard.check(Some("18:00"), day1, 18, 15, open), None);
        assert_eq!(guard.check(Some("18:00"), day1, 18, 30, open), None);

        // 次日恢复额度，且午休时间段返回午休温柔台词。
        let lunch = guard
            .check(Some("12:00"), day2, 12, 30, open)
            .expect("次日午休窗口边界应触发一次");
        assert!(lunch.contains("午休"), "午休文案异常：{lunch}");
        assert_eq!(guard.check(Some("12:00"), day2, 12, 30, open), None);
    }
}

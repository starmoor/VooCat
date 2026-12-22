//! 「我的猫咪」档案卡片中 ID-78 里程碑专属口头禅的展示结构与派生换算逻辑。

use whisker_core::{
    event::MilestoneEggTier,
    world::{
        MILESTONE_EGG_FOCUS_THRESHOLD, MILESTONE_EGG_HYDRATION_THRESHOLD,
        MILESTONE_EGG_PEDOMETER_THRESHOLD, MILESTONE_EGG_PLANT_THRESHOLD,
        MILESTONE_EGG_TODO_THRESHOLD, MilestoneSnapshot,
    },
};

/// 「我的猫咪」档案卡片中展示的 ID-78 里程碑专属口头禅摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MilestoneEggDisplay {
    pub unlocked_count: usize,
    pub total_tiers: usize,
    pub unlocked_lines: Vec<String>,
    pub next_hint: Option<String>,
}

impl MilestoneEggDisplay {
    /// 卡片分区标题（如 `"专属口头禅（已解锁 2/5）"`）。
    pub fn section_title(&self) -> String {
        format!(
            "专属口头禅（已解锁 {}/{}）",
            self.unlocked_count, self.total_tiers
        )
    }

    /// 卡片正文文案（已解锁口头禅列表与下一档解锁提示）。
    pub fn body_text(&self) -> String {
        let mut lines = if self.unlocked_lines.is_empty() {
            vec!["尚未解锁专属口头禅，完成下方小目标即可点亮".to_string()]
        } else {
            self.unlocked_lines.clone()
        };
        if let Some(hint) = &self.next_hint {
            lines.push(format!("下一档：{hint}"));
        }
        lines.join("\n")
    }
}

/// 从 `MilestoneSnapshot`、今日步数与小花盆浇水次数精确派生 ID-78 专属口头禅展示状态。
pub fn derive_milestone_egg_display(
    milestones: MilestoneSnapshot,
    steps_today: u32,
    plant_waterings: u16,
) -> MilestoneEggDisplay {
    let mut unlocked_lines = Vec::new();
    let mut next_hint = None;
    let checks = [
        (
            MilestoneEggTier::FocusChampion,
            u64::from(milestones.pomodoro_completed),
            u64::from(MILESTONE_EGG_FOCUS_THRESHOLD),
            "完成",
            "轮番茄钟",
        ),
        (
            MilestoneEggTier::HydrationHero,
            milestones.drink_checkins,
            MILESTONE_EGG_HYDRATION_THRESHOLD,
            "喝水打卡",
            "次",
        ),
        (
            MilestoneEggTier::TodoSweeper,
            milestones.todo_clears,
            MILESTONE_EGG_TODO_THRESHOLD,
            "清空今日便签",
            "次",
        ),
        (
            MilestoneEggTier::PedometerWalker,
            u64::from(steps_today),
            u64::from(MILESTONE_EGG_PEDOMETER_THRESHOLD),
            "今日巡逻",
            "步",
        ),
        (
            MilestoneEggTier::GreenThumb,
            u64::from(plant_waterings),
            u64::from(MILESTONE_EGG_PLANT_THRESHOLD),
            "小花盆浇水",
            "次",
        ),
    ];
    for (tier, cur, target, verb, unit) in checks {
        if cur >= target {
            unlocked_lines.push(format!("「{}」{}", tier.title(), tier.catchphrase()));
        } else if next_hint.is_none() {
            next_hint = Some(format!("{verb} {target} {unit}（{cur}/{target}）"));
        }
    }
    MilestoneEggDisplay {
        unlocked_count: unlocked_lines.len(),
        total_tiers: MilestoneEggTier::ALL.len(),
        unlocked_lines,
        next_hint,
    }
}

fn parse_steps_from_pedometer(summary: &str) -> u32 {
    summary
        .split("今日巡逻")
        .nth(1)
        .and_then(|r| {
            r.trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()
        })
        .unwrap_or(0)
}

/// 基于现有 `PetProfileView` 的徽章列表与步数摘要派生专属口头禅卡片（不改动 `PetProfileView` 结构）。
pub fn derive_milestone_egg_display_from_profile(
    badges: &[String],
    pedometer_summary: &str,
) -> MilestoneEggDisplay {
    let has = |label: &str| badges.iter().any(|b| b == label);
    let ms = MilestoneSnapshot {
        pomodoro_completed: u32::from(has("番茄达人")) * MILESTONE_EGG_FOCUS_THRESHOLD,
        drink_checkins: u64::from(has("补水达人")) * MILESTONE_EGG_HYDRATION_THRESHOLD,
        todo_clears: u64::from(has("清单一扫光")) * MILESTONE_EGG_TODO_THRESHOLD,
        ..MilestoneSnapshot::default()
    };
    let waterings = u16::from(has("绿植小园丁")) * MILESTONE_EGG_PLANT_THRESHOLD;
    derive_milestone_egg_display(ms, parse_steps_from_pedometer(pedometer_summary), waterings)
}

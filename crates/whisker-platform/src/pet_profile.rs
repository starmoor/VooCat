//! 「我的猫咪」档案与成长卡片的跨平台视图/补丁结构、展示文案换算与测试覆写钩子。

use std::{
    io,
    sync::{Arc, Mutex},
};

use whisker_core::{
    affect::Affect,
    event::MilestoneEggTier,
    stats::{Breed, MAX_AGE_MONTHS, MIN_AGE_MONTHS, format_age, sanitize_age},
    world::{
        MILESTONE_EGG_FOCUS_THRESHOLD, MILESTONE_EGG_HYDRATION_THRESHOLD,
        MILESTONE_EGG_PEDOMETER_THRESHOLD, MILESTONE_EGG_PLANT_THRESHOLD,
        MILESTONE_EGG_TODO_THRESHOLD, MilestoneSnapshot,
    },
};

/// 打开「我的猫咪」档案弹窗时传入的只读视图快照。
#[derive(Debug, Clone, PartialEq)]
pub struct PetProfileView {
    pub name: String,
    pub breed: Breed,
    pub age_months: f32,
    pub body_shape: String,
    pub personality_label: String,
    pub mood_summary: String,
    pub affect: Affect,
    pub companion_days: u32,
    pub intimacy_stage: String,
    pub intimacy_note: String,
    pub today_summary: String,
    /// 今日桌面步数计摘要（如 `"今日巡逻 128 步 · 跳窗 3 次"`）。
    pub pedometer_summary: String,
    /// 近 7 天脱敏专注活跃微条（仅含聚合分钟与活跃天数）。
    pub focus_week_bar: String,
    /// 近 7 天脱敏每日心情微栏（空字符串表示近 7 天暂无心情打卡）。
    pub mood_week_bar: String,
    /// 已解锁的成就徽章名称列表（由陪伴天数、亲密度、显式记忆与今日专注等真实数据派生）。
    pub badges: Vec<String>,
    /// 对话性格倾向：粘人度（0..=100）。
    pub personality_clinginess: u8,
    /// 对话性格倾向：傲娇度（0..=100）。
    pub personality_tsundere: u8,
    /// 对话性格倾向：话痨度（0..=100）。
    pub personality_chattiness: u8,
    /// 当前已持久化的显式长期记忆列表（可读原文本）。
    pub memories: Vec<String>,
}

/// 用户在「我的猫咪」档案卡片点击保存后回传的变更补丁。
#[derive(Debug, Clone, PartialEq)]
pub struct PetProfilePatch {
    pub name: String,
    pub breed: Breed,
    pub age_months: f32,
    /// 对话性格倾向：粘人度（0..=100）。
    pub personality_clinginess: u8,
    /// 对话性格倾向：傲娇度（0..=100）。
    pub personality_tsundere: u8,
    /// 对话性格倾向：话痨度（0..=100）。
    pub personality_chattiness: u8,
    /// 本次在档案卡片中新增的显式长期记忆条目。
    pub add_memories: Vec<String>,
    /// 本次在档案卡片中移除的既有显式长期记忆原文。
    pub remove_memories: Vec<String>,
}

/// 供离线单元测试注入的档案弹窗处理回调（生产环境为空，走原生平台实现）。
pub type PetProfileDialogOpener =
    Arc<dyn Fn(&PetProfileView) -> io::Result<Option<PetProfilePatch>> + Send + Sync>;

static DIALOG_OPENER: Mutex<Option<PetProfileDialogOpener>> = Mutex::new(None);

/// 设置或清空「我的猫咪」档案弹窗的测试覆写回调。
pub fn set_dialog_opener(opener: Option<PetProfileDialogOpener>) {
    *DIALOG_OPENER.lock().unwrap_or_else(|e| e.into_inner()) = opener;
}

/// 若注册了测试覆写回调则直接调用并返回 `Some(result)`，否则返回 `None` 交由平台原生弹窗处理。
pub fn try_open_with_override(
    view: &PetProfileView,
) -> Option<io::Result<Option<PetProfilePatch>>> {
    let opener = DIALOG_OPENER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    opener.map(|f| f(view))
}

/// 清洗用户在「猫咪记住的事」输入框填写的单条显式记忆（去首尾空白、换行归空格、限长 80 字）。
pub fn normalize_memory_input(raw: &str) -> Result<String, &'static str> {
    let collapsed: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        return Err("请先输入想让猫咪记住的事");
    }
    let clipped: String = trimmed.chars().take(80).collect();
    Ok(clipped)
}

/// 将体重数值（`0..=100`）映射为简洁体型描述。
pub fn body_shape_label(weight: f32) -> &'static str {
    let w = if weight.is_finite() { weight } else { 50.0 };
    if w < 30.0 {
        "偏瘦苗条"
    } else if w < 62.0 {
        "匀称轻盈"
    } else if w < 80.0 {
        "圆润软糯"
    } else {
        "胖乎乎毛团"
    }
}

/// 将猫龄（月）映射为成长阶段标签。
pub fn age_stage_label(age_months: f32) -> &'static str {
    let m = sanitize_age(age_months);
    if m < 6.0 {
        "小奶猫"
    } else if m < 12.0 {
        "少年猫"
    } else if m < 84.0 {
        "成年猫"
    } else {
        "资深老猫"
    }
}

/// 组合月龄格式化与成长阶段文案（如 `"1岁2个月 · 成年猫"`）。
pub fn format_age_with_stage(age_months: f32) -> String {
    let m = sanitize_age(age_months);
    format!("{} · {}", format_age(m), age_stage_label(m))
}

/// 将核心三情绪与综合心情分数（`-1.0..=1.0`）汇总为简短状态文案。
pub fn mood_summary(mood: f32, affect: Affect) -> String {
    let m = if mood.is_finite() {
        mood.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let tone = if m >= 0.45 {
        "状态很舒展"
    } else if m >= 0.05 {
        "安稳放松"
    } else if m >= -0.35 {
        "有点犯懒"
    } else {
        "情绪略紧绷"
    };
    format!("{} · {tone}", affect.label())
}

/// 按累计陪伴天数与当前愉悦度给出亲密阶段与一句克制说明。
pub fn intimacy_milestone(companion_days: u32, happiness: f32) -> (&'static str, &'static str) {
    let happy = if happiness.is_finite() {
        happiness
    } else {
        50.0
    };
    if companion_days >= 100 {
        ("百年老友", "彼此的桌面节奏已经默契十足")
    } else if companion_days >= 30 {
        ("铁杆搭子", "每天开机都会安心守在你手边")
    } else if companion_days >= 7 {
        ("熟络伙伴", "已经记住你常待的窗口与作息")
    } else if companion_days >= 3 || happy >= 75.0 {
        ("渐渐亲近", "愿意主动凑过来蹭一蹭屏幕")
    } else {
        ("初来乍到", "正在熟悉你的桌面和键盘声音")
    }
}

/// 解析并校验用户输入的猫龄月数（支持整数或一位小数，范围 `2..=360` 个月）。
pub fn parse_age_months(raw: &str) -> Result<f32, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请填写猫龄（月）");
    }
    let val: f32 = trimmed.parse().map_err(|_| "猫龄需填写数字（月）")?;
    if !val.is_finite() || !(MIN_AGE_MONTHS..=MAX_AGE_MONTHS).contains(&val) {
        return Err("猫龄需在 2 到 360 个月之间");
    }
    Ok((val * 10.0).round() / 10.0)
}

/// 解析并校验性格倾向数值输入（`0..=100` 整数）。
pub fn parse_personality_trait(raw: &str, label: &str) -> Result<u8, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("请填写{label}（0-100）"));
    }
    let val: u16 = trimmed
        .parse()
        .map_err(|_| format!("{label}需填写 0 到 100 的整数"))?;
    if val > 100 {
        return Err(format!("{label}需在 0 到 100 之间"));
    }
    Ok(val as u8)
}

/// 按陪伴天数、当前愉悦度、显式记忆条数、今日专注记录与真实运行期互动里程碑派生已解锁的成就徽章列表。
pub fn derive_achievement_badges(
    companion_days: u32,
    happiness: f32,
    memory_count: usize,
    has_today_focus: bool,
    milestones: MilestoneSnapshot,
) -> Vec<String> {
    let mut badges = Vec::new();
    if companion_days >= 1 {
        badges.push("初遇同行".to_string());
    }
    if companion_days >= 7 {
        badges.push("七日相伴".to_string());
    }
    if companion_days >= 30 {
        badges.push("满月挚友".to_string());
    }
    if memory_count >= 3 {
        badges.push("记忆收藏家".to_string());
    }
    if has_today_focus {
        badges.push("专注搭子".to_string());
    }
    let happy = if happiness.is_finite() {
        happiness
    } else {
        0.0
    };
    if happy >= 80.0 {
        badges.push("心意相通".to_string());
    }
    for (unlocked, label) in [
        (milestones.laser_catches >= 1, "追逐猎手"),
        (milestones.peek_box_swats >= 1, "纸箱特工"),
        (milestones.treats_fed >= 1, "零食鉴赏家"),
        (milestones.yarn_bats >= 1, "毛线球大师"),
        (milestones.purr_sessions >= 1, "呼噜发动机"),
        (milestones.sunbath_sessions >= 1, "暖阳打盹王"),
        (milestones.scratch_sessions >= 1, "抓板解压官"),
        (milestones.pomodoro_completed >= 1, "番茄达人"),
        (milestones.drink_checkins >= 1, "补水达人"),
        (milestones.todo_clears >= 1, "清单一扫光"),
    ] {
        if unlocked {
            badges.push(label.to_string());
        }
    }
    badges
}

/// 若桌面小花盆累计浇水达到 3 次，返回「绿植小园丁」成就徽章文案。
pub fn plant_gardener_badge(plant_waterings: u16) -> Option<&'static str> {
    (plant_waterings >= 3).then_some("绿植小园丁")
}

/// 在既有成就徽章列表中按需补充小花盆「绿植小园丁」徽章（不重复追加）。
pub fn extend_badges_with_plant(badges: &mut Vec<String>, plant_waterings: u16) {
    if let Some(label) = plant_gardener_badge(plant_waterings)
        && !badges.iter().any(|b| b == label)
    {
        badges.push(label.to_string());
    }
}

/// 将已解锁成就徽章列表格式化为单行摘要文案。
pub fn format_badges_summary(badges: &[String]) -> String {
    if badges.is_empty() {
        "尚未解锁徽章，多陪陪我就能点亮哦".to_string()
    } else {
        format!("已解锁 {} 枚：{}", badges.len(), badges.join(" · "))
    }
}

/// 将今日猫步数与跳窗次数格式化为「我的猫咪」档案卡片中的单行摘要。
pub fn format_pedometer_summary(steps_today: u32, window_jumps_today: u32) -> String {
    format!("今日巡逻 {steps_today} 步 · 跳窗 {window_jumps_today} 次")
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_body_shape_and_age_stage() {
        for (w, label) in [
            (22.0, "偏瘦苗条"),
            (50.0, "匀称轻盈"),
            (72.0, "圆润软糯"),
            (88.0, "胖乎乎毛团"),
        ] {
            assert_eq!(body_shape_label(w), label);
        }
        for (m, label) in [
            (4.0, "小奶猫"),
            (9.0, "少年猫"),
            (18.0, "成年猫"),
            (96.0, "资深老猫"),
        ] {
            assert_eq!(age_stage_label(m), label);
        }
        assert!(format_age_with_stage(14.0).contains("成年猫"));
    }

    #[test]
    fn formats_mood_and_intimacy_milestones() {
        let calm = mood_summary(0.2, Affect::default());
        assert_eq!(calm, "平静 · 安稳放松");
        let happy = mood_summary(
            0.7,
            Affect {
                joy: 0.8,
                fear: 0.0,
                anger: 0.0,
            },
        );
        assert_eq!(happy, "开心 · 状态很舒展");
        for (d, h, label) in [
            (1, 50.0, "初来乍到"),
            (4, 50.0, "渐渐亲近"),
            (10, 60.0, "熟络伙伴"),
            (35, 60.0, "铁杆搭子"),
            (120, 60.0, "百年老友"),
        ] {
            assert_eq!(intimacy_milestone(d, h).0, label);
        }
    }

    #[test]
    fn validates_age_months_and_memory_input() {
        assert_eq!(
            (parse_age_months("12"), parse_age_months(" 6.5 ")),
            (Ok(12.0), Ok(6.5))
        );
        for bad in ["", "abc", "1", "361", "NaN"] {
            assert!(parse_age_months(bad).is_err());
        }
        assert!(normalize_memory_input("   \n\t ").is_err());
        assert_eq!(
            normalize_memory_input("  喜欢喝\n美式  咖啡 "),
            Ok("喜欢喝 美式 咖啡".into())
        );
        assert_eq!(
            normalize_memory_input(&"猫".repeat(120))
                .unwrap()
                .chars()
                .count(),
            80
        );
    }

    #[test]
    fn derives_achievement_badges_and_parses_personality_traits() {
        let empty_ms = MilestoneSnapshot::default();
        let starter = derive_achievement_badges(1, 50.0, 0, false, empty_ms);
        assert_eq!(starter, vec!["初遇同行"]);
        assert!(format_badges_summary(&starter).contains("已解锁 1 枚"));
        assert!(format_badges_summary(&[]).contains("尚未解锁"));

        let full_ms = MilestoneSnapshot {
            laser_catches: 2,
            peek_box_swats: 1,
            treats_fed: 3,
            yarn_bats: 1,
            purr_sessions: 1,
            sunbath_sessions: 1,
            scratch_sessions: 1,
            pomodoro_completed: 2,
            drink_checkins: 2,
            todo_clears: 1,
        };
        let veteran = derive_achievement_badges(35, 85.0, 4, true, full_ms);
        for expected in [
            "初遇同行",
            "七日相伴",
            "满月挚友",
            "记忆收藏家",
            "专注搭子",
            "心意相通",
            "追逐猎手",
            "纸箱特工",
            "零食鉴赏家",
            "毛线球大师",
            "呼噜发动机",
            "暖阳打盹王",
            "抓板解压官",
            "番茄达人",
            "补水达人",
            "清单一扫光",
        ] {
            assert!(veteran.iter().any(|b| b == expected), "{veteran:?}");
        }

        assert_eq!(parse_personality_trait(" 75 ", "粘人度"), Ok(75));
        assert_eq!(parse_personality_trait("0", "傲娇度"), Ok(0));
        assert_eq!(parse_personality_trait("100", "话痨度"), Ok(100));
        assert!(parse_personality_trait("", "粘人度").is_err());
        assert!(parse_personality_trait("101", "傲娇度").is_err());
        assert!(parse_personality_trait("-1", "话痨度").is_err());

        // 桌面小花盆「绿植小园丁」徽章（>= 3 次解锁且不重复追加）。
        assert_eq!(plant_gardener_badge(0), None);
        assert_eq!(plant_gardener_badge(2), None);
        assert_eq!(plant_gardener_badge(3), Some("绿植小园丁"));
        let mut plant_badges = vec!["初遇同行".to_string()];
        extend_badges_with_plant(&mut plant_badges, 2);
        assert_eq!(plant_badges, vec!["初遇同行"]);
        extend_badges_with_plant(&mut plant_badges, 3);
        extend_badges_with_plant(&mut plant_badges, 8);
        assert_eq!(plant_badges, vec!["初遇同行", "绿植小园丁"]);
    }

    #[test]
    fn dialog_opener_override_round_trips() {
        let view = PetProfileView {
            name: "橘橘".into(),
            breed: Breed::OrangeTabby,
            age_months: 12.0,
            body_shape: "匀称轻盈".into(),
            personality_label: "温顺黏人".into(),
            mood_summary: "平静 · 安稳放松".into(),
            affect: Affect::default(),
            companion_days: 5,
            intimacy_stage: "渐渐亲近".into(),
            intimacy_note: "愿意主动凑过来蹭一蹭屏幕".into(),
            today_summary: "今天一起安静待了 45 分钟".into(),
            pedometer_summary: format_pedometer_summary(128, 3),
            focus_week_bar: "近7天 ··▂▄▆█▂（5天/170分）".into(),
            mood_week_bar: "近7天心情：···✨😌☕☀️".into(),
            badges: vec!["初遇同行".into(), "专注搭子".into()],
            personality_clinginess: 65,
            personality_tsundere: 25,
            personality_chattiness: 70,
            memories: vec!["喜欢热拿铁".into()],
        };
        set_dialog_opener(Some(Arc::new(|v| {
            Ok(Some(PetProfilePatch {
                name: format!("{}二号", v.name),
                breed: Breed::Ragdoll,
                age_months: 18.0,
                personality_clinginess: 80,
                personality_tsundere: 15,
                personality_chattiness: 60,
                add_memories: vec!["周末爱睡懒觉".into()],
                remove_memories: v.memories.clone(),
            }))
        })));
        let res = try_open_with_override(&view)
            .expect("已注入覆写回调")
            .expect("回调不应失败")
            .expect("应返回补丁");
        set_dialog_opener(None);
        assert_eq!(res.name, "橘橘二号");
        assert_eq!(res.breed, Breed::Ragdoll);
        assert_eq!(res.age_months, 18.0);
        assert_eq!(res.personality_clinginess, 80);
        assert_eq!(res.personality_tsundere, 15);
        assert_eq!(res.personality_chattiness, 60);
        assert_eq!(res.add_memories, vec!["周末爱睡懒觉"]);
        assert_eq!(res.remove_memories, vec!["喜欢热拿铁"]);
        assert!(try_open_with_override(&view).is_none());
        assert_eq!(
            format_pedometer_summary(128, 3),
            "今日巡逻 128 步 · 跳窗 3 次"
        );
        assert_eq!(format_pedometer_summary(0, 0), "今日巡逻 0 步 · 跳窗 0 次");
    }

    #[test]
    fn derives_milestone_egg_display_states() {
        let empty = derive_milestone_egg_display(MilestoneSnapshot::default(), 0, 0);
        assert_eq!((empty.unlocked_count, empty.total_tiers), (0, 5));
        assert_eq!(empty.section_title(), "专属口头禅（已解锁 0/5）");
        assert!(empty.body_text().contains("尚未解锁"));
        assert!(empty.next_hint.as_deref().unwrap_or("").contains("番茄钟"));
        let p_ms = MilestoneSnapshot {
            pomodoro_completed: 1,
            todo_clears: 1,
            ..Default::default()
        };
        let partial = derive_milestone_egg_display(p_ms, 150, 2);
        assert_eq!(partial.unlocked_count, 3);
        assert!(
            partial.body_text().contains("专注达人") && partial.body_text().contains("桌面漫步王")
        );
        let f_ms = MilestoneSnapshot {
            pomodoro_completed: 2,
            drink_checkins: 3,
            todo_clears: 1,
            ..Default::default()
        };
        let full = derive_milestone_egg_display(f_ms, 120, 5);
        assert_eq!((full.unlocked_count, full.next_hint), (5, None));
        let prof = derive_milestone_egg_display_from_profile(
            &["番茄达人".into(), "绿植小园丁".into()],
            "今日巡逻 128 步 · 跳窗 2 次",
        );
        assert_eq!(prof.unlocked_count, 3);
        assert!(prof.body_text().contains("绿植小园丁"));
    }
}

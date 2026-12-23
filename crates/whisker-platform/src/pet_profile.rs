//! 「我的猫咪」档案与成长卡片的跨平台视图/补丁结构、展示文案换算与测试覆写钩子。
//! 子模块导航：里程碑专属口头禅展示派生 `eggs`；档案换算与校验单元测试 `tests`。

mod eggs;
#[cfg(test)]
mod tests;

pub use eggs::{
    MilestoneEggDisplay, derive_milestone_egg_display, derive_milestone_egg_display_from_profile,
};

use std::{
    io,
    sync::{Arc, Mutex},
};

use whisker_core::{
    affect::Affect,
    stats::{Breed, MAX_AGE_MONTHS, MIN_AGE_MONTHS, format_age, sanitize_age},
    world::MilestoneSnapshot,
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

/// 校验并构造「我的猫咪」档案保存补丁（零平台依赖，供各平台档案弹窗与离线单测共用）。
#[allow(clippy::too_many_arguments)]
pub fn validate_profile_patch(
    raw_name: &str,
    breed_idx: usize,
    raw_age: &str,
    raw_clinginess: &str,
    raw_tsundere: &str,
    raw_chattiness: &str,
    add_memories: Vec<String>,
    remove_memories: Vec<String>,
) -> Result<PetProfilePatch, String> {
    let name = raw_name.trim();
    if name.is_empty() {
        return Err("请填写猫咪名字".to_string());
    }
    let age_months = parse_age_months(raw_age).map_err(str::to_string)?;
    let personality_clinginess = parse_personality_trait(raw_clinginess, "粘人度")?;
    let personality_tsundere = parse_personality_trait(raw_tsundere, "傲娇度")?;
    let personality_chattiness = parse_personality_trait(raw_chattiness, "话痨度")?;
    let breed = whisker_core::stats::BREEDS
        .get(breed_idx)
        .copied()
        .unwrap_or(whisker_core::stats::BREEDS[0]);
    Ok(PetProfilePatch {
        name: name.to_string(),
        breed,
        age_months,
        personality_clinginess,
        personality_tsundere,
        personality_chattiness,
        add_memories,
        remove_memories,
    })
}

//! Phase 2 T6 调试面板 4 分区 UI 视图模型与 Win7 微软雅黑兼容纯文本/JSON 渲染器（零彩色 Emoji）。

use serde_json::{Value, json};
use whisker_platform::bio_debug::{
    BioDebugSnapshot, BioTimeStep, GrowthPacePreset, MAX_RECENT_BIO_LOGS,
};

/// 顶部 `BioTuning` 非默认覆盖警示条文案（严格兼容 Win7 微软雅黑，零彩色 Emoji）。
pub(in crate::runtime) const BIO_TUNING_WIN7_BANNER: &str =
    "[警示] BioTuning 参数已临时覆盖（仅内存生效，未落盘）";

/// 单个面板键值行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct BioPanelRow {
    pub label: String,
    pub value: String,
}

impl BioPanelRow {
    fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "label": self.label,
            "value": self.value,
        })
    }
}

/// 单个面板可触发按钮项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct BioPanelButton {
    pub action_key: String,
    pub label: String,
    pub active: bool,
}

impl BioPanelButton {
    fn new(action_key: impl Into<String>, label: impl Into<String>, active: bool) -> Self {
        Self {
            action_key: action_key.into(),
            label: label.into(),
            active,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "action_key": self.action_key,
            "label": self.label,
            "active": self.active,
        })
    }
}

/// T6 调试面板单个分区结构。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct BioPanelSection {
    pub id: &'static str,
    pub title: &'static str,
    pub rows: Vec<BioPanelRow>,
    pub buttons: Vec<BioPanelButton>,
    pub notes: Vec<String>,
}

impl BioPanelSection {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "rows": self.rows.iter().map(BioPanelRow::to_json).collect::<Vec<_>>(),
            "buttons": self.buttons.iter().map(BioPanelButton::to_json).collect::<Vec<_>>(),
            "notes": self.notes,
        })
    }
}

/// Phase 2 T6 调试面板 4 分区完整视图（与具体 Win32 控件解耦，全部文案兼容 Win7 微软雅黑）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime) struct BioDebugPanelView {
    /// 存在非默认 `BioTuning` 覆盖时的顶部醒目警示条；默认态为 `None`。
    pub override_banner: Option<&'static str>,
    /// 是否展示「一键恢复默认」按钮（与 `override_banner.is_some()` 保持一致）。
    pub show_reset_tuning: bool,
    /// 4 个有序功能分区：实时生理遥测、状态写入与时间推进、`BioTuning` 覆盖、计算型指南与审计流。
    pub sections: [BioPanelSection; 4],
}

impl BioDebugPanelView {
    /// 由 `BioDebugSnapshot` 构建 T6 四分区调试面板视图。
    pub(in crate::runtime) fn from_snapshot(snap: &BioDebugSnapshot) -> Self {
        let overridden = snap.override_banner.is_some() || snap.tuning.is_overridden();
        let override_banner = overridden.then_some(BIO_TUNING_WIN7_BANNER);

        let sec_telemetry = build_telemetry_section(snap);
        let sec_state_time = build_state_and_time_section(snap);
        let sec_tuning = build_tuning_section(snap, overridden);
        let sec_guide_audit = build_guide_and_audit_section(snap);

        Self {
            override_banner,
            show_reset_tuning: overridden,
            sections: [sec_telemetry, sec_state_time, sec_tuning, sec_guide_audit],
        }
    }

    /// 渲染为 Win7 微软雅黑兼容的多行纯文本视图（零彩色 Emoji）。
    pub(in crate::runtime) fn render_plain_text(&self) -> String {
        let mut lines = Vec::new();
        if let Some(banner) = self.override_banner {
            lines.push(banner.to_string());
        }
        for section in &self.sections {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push(format!("=== {} ===", section.title));
            for row in &section.rows {
                lines.push(format!("  {}: {}", row.label, row.value));
            }
            if !section.buttons.is_empty() {
                let btn_labels: Vec<String> = section
                    .buttons
                    .iter()
                    .map(|b| {
                        if b.active {
                            format!("[* {}]", b.label)
                        } else {
                            format!("[{}]", b.label)
                        }
                    })
                    .collect();
                lines.push(format!("  操作: {}", btn_labels.join(" ")));
            }
            for note in &section.notes {
                lines.push(format!("  - {note}"));
            }
        }
        lines.join("\n")
    }

    /// 序列化为结构化 JSON（供 `status --json` 与 `bio-debug` 控制命令复用）。
    pub(in crate::runtime) fn to_json(&self) -> Value {
        json!({
            "override_banner": self.override_banner,
            "show_reset_tuning": self.show_reset_tuning,
            "sections": self.sections.iter().map(BioPanelSection::to_json).collect::<Vec<_>>(),
        })
    }
}

fn pace_label(growth_pace: f32) -> String {
    match GrowthPacePreset::from_multiplier(growth_pace) {
        Some(preset) => format!("{}（{}）", preset.label(), preset.key()),
        None => format!("{growth_pace:.2}×（自定义）"),
    }
}

fn build_telemetry_section(snap: &BioDebugSnapshot) -> BioPanelSection {
    let st = &snap.state;
    let tel = &snap.telemetry;
    let h = &tel.habits;
    BioPanelSection {
        id: "telemetry",
        title: "1. 实时生理遥测（只读）",
        rows: vec![
            BioPanelRow::new(
                "体态（体脂 / 肌肉）",
                format!("{:.1} / {:.1}", st.body_fat, st.muscle),
            ),
            BioPanelRow::new(
                "代谢（BMR / 能量结余 / 活跃消耗）",
                format!(
                    "{:.1} kcal/h / {:+.1} kcal / {:.1} kcal",
                    tel.bmr_per_hour, tel.energy_balance, tel.daily_active_kcal
                ),
            ),
            BioPanelRow::new(
                "胃容积 / 零食犯腻",
                format!(
                    "{:.0}% / {:.0}%",
                    st.stomach_fullness * 100.0,
                    st.treat_satiation * 100.0
                ),
            ),
            BioPanelRow::new(
                "社交电量 / 过刺激",
                format!(
                    "{:.0}% / {}",
                    st.social_battery * 100.0,
                    if tel.overstimulated {
                        "过刺激迟滞中"
                    } else {
                        "正常"
                    }
                ),
            ),
            BioPanelRow::new(
                "信任度 / 露肚皮边界",
                format!(
                    "{:.1} / {}",
                    st.trust,
                    if tel.belly_unlocked {
                        "已解锁舒适区"
                    } else {
                        "未解锁"
                    }
                ),
            ),
            BioPanelRow::new("成长倍率档位", pace_label(snap.tuning.growth_pace)),
            BioPanelRow::new(
                "L4 派生（软硬 / 依赖 / 活力）",
                format!(
                    "{:.1} / {:.1} / {:.1}",
                    tel.effective_softness, tel.effective_dependency, tel.effective_lively
                ),
            ),
            BioPanelRow::new(
                "玩法亲和度",
                format!(
                    "毛线球 {:.2} | 纸箱 {:.2} | 晒太阳 {:.2} | 猫窝 {:.2} | 抓板 {:.2}",
                    h.yarn_ball, h.peek_box, h.sunbath, h.cozy_nest, h.scratch_break
                ),
            ),
            BioPanelRow::new(
                "主人作息相位微偏",
                format!("{:+.2} h", tel.owner_peak_hour_offset),
            ),
        ],
        buttons: Vec::new(),
        notes: Vec::new(),
    }
}

fn build_state_and_time_section(snap: &BioDebugSnapshot) -> BioPanelSection {
    let st = &snap.state;
    let buttons = BioTimeStep::ALL
        .into_iter()
        .map(|step| BioPanelButton::new(step.key(), step.label(), false))
        .collect();
    BioPanelSection {
        id: "state_and_time",
        title: "2. 状态写入与时间推进",
        rows: vec![
            BioPanelRow::new("体脂 body_fat [0..100]", format!("{:.1}", st.body_fat)),
            BioPanelRow::new("肌肉 muscle [0..100]", format!("{:.1}", st.muscle)),
            BioPanelRow::new(
                "胃充盈 stomach_fullness [0..1]",
                format!("{:.2}", st.stomach_fullness),
            ),
            BioPanelRow::new(
                "零食犯腻 treat_satiation [0..1]",
                format!("{:.2}", st.treat_satiation),
            ),
            BioPanelRow::new(
                "能量结余 energy_balance [-300..300]",
                format!("{:+.1} kcal", st.energy_balance),
            ),
            BioPanelRow::new(
                "社交电量 social_battery [0..1]",
                format!("{:.2}", st.social_battery),
            ),
            BioPanelRow::new("信任 trust [0..100]", format!("{:.1}", st.trust)),
            BioPanelRow::new(
                "瞬时情绪 Affect [喜 / 惧 / 怒]",
                format!(
                    "{:.2} / {:.2} / {:.2}",
                    st.affect[0], st.affect[1], st.affect[2]
                ),
            ),
        ],
        buttons,
        notes: vec!["+1h 走真实在线步进；+8h 过夜 / +24h / +3d 离线走 4 档离线追赶。".to_string()],
    }
}

fn build_tuning_section(snap: &BioDebugSnapshot, overridden: bool) -> BioPanelSection {
    let t = &snap.tuning;
    let current_preset = GrowthPacePreset::from_multiplier(t.growth_pace);
    let mut buttons: Vec<BioPanelButton> = GrowthPacePreset::ALL
        .into_iter()
        .map(|preset| {
            BioPanelButton::new(preset.key(), preset.label(), current_preset == Some(preset))
        })
        .collect();
    buttons.push(BioPanelButton::new(
        "reset_tuning",
        "一键恢复默认",
        overridden,
    ));

    let trust_cap_text = match t.trust_daily_cap_override {
        Some(cap) => format!("{cap:.2}/天（手动覆盖）"),
        None => format!("{:.2}/天（按倍率派生）", t.effective_trust_daily_cap()),
    };

    BioPanelSection {
        id: "tuning",
        title: "3. BioTuning 运行时覆盖（仅内存）",
        rows: vec![
            BioPanelRow::new(
                "覆盖状态",
                if overridden {
                    "已临时覆盖（未落盘）"
                } else {
                    "默认参数"
                },
            ),
            BioPanelRow::new("成长节奏 growth_pace", pace_label(t.growth_pace)),
            BioPanelRow::new(
                "囤脂基准 / 生效汇率",
                format!(
                    "{:.1} / {:.1} kcal/+1",
                    t.fat_gain_kcal_base,
                    t.effective_fat_gain_kcal_per_unit()
                ),
            ),
            BioPanelRow::new(
                "燃脂基准 / 生效汇率",
                format!(
                    "{:.1} / {:.1} kcal/-1",
                    t.fat_burn_kcal_base,
                    t.effective_fat_burn_kcal_per_unit()
                ),
            ),
            BioPanelRow::new(
                "糖原缓冲死区 energy_deadzone_kcal",
                format!("±{:.1} kcal", t.energy_deadzone_kcal),
            ),
            BioPanelRow::new(
                "主食 / 零食拒食阈值",
                format!(
                    "{:.2} / {:.2}",
                    t.meal_refuse_fullness, t.treat_refuse_satiation
                ),
            ),
            BioPanelRow::new(
                "社交电量基础耗速",
                format!("{:.3}/s", t.social_battery_drain_per_sec),
            ),
            BioPanelRow::new("单日信任增量上限", trust_cap_text),
        ],
        buttons,
        notes: vec![
            "BioTuning 严格仅驻留内存，绝不写入 profile.json 或 settings.toml，重启自动归零。"
                .to_string(),
        ],
    }
}

fn build_guide_and_audit_section(snap: &BioDebugSnapshot) -> BioPanelSection {
    let guide_lines = snap.guide.summary_lines();
    let mut rows = Vec::with_capacity(guide_lines.len() + 1);
    for (idx, line) in guide_lines.into_iter().enumerate() {
        let label = match idx {
            0 => "日维持热量",
            1 => "变圆 / 变胖预计",
            2 => "变瘦回落预计",
            3 => "露肚皮解锁预计",
            _ => "速算指引",
        };
        rows.push(BioPanelRow::new(label, line));
    }
    rows.push(BioPanelRow::new(
        "target=\"bio\" 审计流",
        format!(
            "最近 {} / {} 条",
            snap.telemetry.recent_bio_logs.len(),
            MAX_RECENT_BIO_LOGS
        ),
    ));

    let notes = if snap.telemetry.recent_bio_logs.is_empty() {
        vec!["暂无 target=\"bio\" 审计日志。".to_string()]
    } else {
        snap.telemetry
            .recent_bio_logs
            .iter()
            .map(|entry| format!("[{}] {}", entry.level.as_str(), entry.format_line()))
            .collect()
    };

    BioPanelSection {
        id: "guide_and_audit",
        title: "4. 计算型指南与 target=\"bio\" 审计流",
        rows,
        buttons: Vec::new(),
        notes,
    }
}

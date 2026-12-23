//! 跨平台「猫咪属性面板」视图契约：统一基础资料、双层心情、公开状态条、体态摘要与照护提示的数据模型及纯函数格式化辅助。

/// 状态条的语义分级，供各平台映射健康、提醒与预警配色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterTone {
    /// 状态充足或健康。
    Good,
    /// 状态中等，可温和提醒照护。
    Notice,
    /// 状态偏低，需要及时关注。
    Warn,
}

/// 单条公开状态条的展示数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeMeter {
    /// 公开维度名称（如 `"饱食度"`、`"水分"`、`"精力"`、`"健康"`）。
    pub label: String,
    /// 归一化百分比 `0..=100`。
    pub percent: u8,
    /// 面向用户的自然状态文案（如 `"吃饱啦"`、`"该喝水了"`）。
    pub status_text: String,
    /// 状态条语义分级。
    pub tone: MeterTone,
}

/// 瞬时情绪单通道的强度视图（对应开心 / 惊恐 / 愤怒三通道）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffectChannelView {
    /// 通道中文标签。
    pub label: &'static str,
    /// 归一化强度百分比 `0..=100`。
    pub percent: u8,
}

/// 跨平台「公开猫咪属性面板」的只读视图快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatAttributesView {
    /// 猫咪名称。
    pub name: String,
    /// 品种展示文案。
    pub breed_label: String,
    /// 年龄阶段展示文案。
    pub age_label: String,
    /// 性格展示文案。
    pub personality_label: String,
    /// 当前面板主题标识。
    pub ui_theme: String,
    /// 长期心境底色文案。
    pub mood_tone_label: String,
    /// 长期心境底色百分比 `0..=100`。
    pub mood_percent: u8,
    /// 瞬时主导情绪文案。
    pub affect_label: String,
    /// 瞬时情绪三通道（开心 / 惊恐 / 愤怒）。
    pub affect_channels: [AffectChannelView; 3],
    /// 公开核心状态条（饱食度、水分、精力、健康）。
    pub meters: Vec<AttributeMeter>,
    /// 体态分级文案。
    pub body_condition_label: String,
    /// 体重展示文案（如 `"4.5 kg"`）。
    pub body_weight_label: String,
    /// 体脂百分比 `0..=100`。
    pub body_fat_percent: u8,
    /// 肌肉量百分比 `0..=100`。
    pub muscle_percent: u8,
    /// 轻互动照护提示文案。
    pub care_hint: String,
}

/// 将 `0.0..=100.0` 的浮点数值安全钳位并四舍五入为百分比整数 `0..=100`。
pub fn clamp_percent(value: f32) -> u8 {
    if value.is_nan() || value <= 0.0 {
        0
    } else if !value.is_finite() || value >= 100.0 {
        100
    } else {
        value.round().clamp(0.0, 100.0) as u8
    }
}

/// 将 `0.0..=1.0` 的归一化通道强度安全转换为百分比整数 `0..=100`。
pub fn clamp_unit_percent(value: f32) -> u8 {
    if value.is_nan() || value <= 0.0 {
        0
    } else if !value.is_finite() || value >= 1.0 {
        100
    } else {
        (value * 100.0).round().clamp(0.0, 100.0) as u8
    }
}

/// 根据百分比计算状态条语义分级：`>= 65` 为 `Good`，`35..=64` 为 `Notice`，`< 35` 为 `Warn`。
pub fn meter_tone_for_percent(percent: u8) -> MeterTone {
    if percent >= 65 {
        MeterTone::Good
    } else if percent >= 35 {
        MeterTone::Notice
    } else {
        MeterTone::Warn
    }
}

/// 格式化体重为中文面板展示字符串（如 `"4.5 kg"`）；非正数或非有限值返回 `"—"`。
pub fn format_body_weight_kg(weight_kg: f32) -> String {
    if !weight_kg.is_finite() || weight_kg <= 0.0 {
        "—".to_string()
    } else {
        format!("{weight_kg:.1} kg")
    }
}

/// 将归一化三通道情绪值（开心 / 惊恐 / 愤怒）构造为展示数组。
pub fn build_affect_channels(joy: f32, fear: f32, anger: f32) -> [AffectChannelView; 3] {
    [
        AffectChannelView {
            label: "开心",
            percent: clamp_unit_percent(joy),
        },
        AffectChannelView {
            label: "惊恐",
            percent: clamp_unit_percent(fear),
        },
        AffectChannelView {
            label: "愤怒",
            percent: clamp_unit_percent(anger),
        },
    ]
}

/// 构造单条公开状态条，并按百分比自动匹配自然状态文案与语义分级。
pub fn build_attribute_meter(
    label: impl Into<String>,
    percent: u8,
    good_text: &str,
    notice_text: &str,
    warn_text: &str,
) -> AttributeMeter {
    let clamped = percent.min(100);
    let tone = meter_tone_for_percent(clamped);
    let status_text = match tone {
        MeterTone::Good => good_text,
        MeterTone::Notice => notice_text,
        MeterTone::Warn => warn_text,
    }
    .to_string();
    AttributeMeter {
        label: label.into(),
        percent: clamped,
        status_text,
        tone,
    }
}

/// 构造公开核心四项状态条：饱食度、水分、精力、健康。
pub fn build_core_meters(
    fullness: f32,
    hydration: f32,
    energy: f32,
    health: f32,
) -> Vec<AttributeMeter> {
    vec![
        build_attribute_meter(
            "饱食度",
            clamp_percent(fullness),
            "饱饱的",
            "有点饿了",
            "饿得咕咕叫",
        ),
        build_attribute_meter(
            "水分",
            clamp_percent(hydration),
            "水分充足",
            "该喝点水了",
            "有点渴啦",
        ),
        build_attribute_meter(
            "精力",
            clamp_percent(energy),
            "精神满满",
            "略显困倦",
            "想趴下打盹",
        ),
        build_attribute_meter(
            "健康",
            clamp_percent(health),
            "元气满满",
            "留意休息",
            "需要多照顾",
        ),
    ]
}

/// 根据状态条最低项生成一句轻互动照护提示。
pub fn default_care_hint(meters: &[AttributeMeter]) -> String {
    let lowest = meters.iter().min_by_key(|m| m.percent);
    match lowest {
        Some(m) if m.tone == MeterTone::Warn => {
            format!("{}偏低，快去照顾一下吧。", m.label)
        }
        Some(m) if m.tone == MeterTone::Notice => {
            format!("{}稍有回落，有空记得补一补。", m.label)
        }
        _ => "状态很舒展，陪它待一会儿也不错。".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_percent_and_unit_percent_handle_boundaries_and_non_finite() {
        assert_eq!(clamp_percent(f32::NAN), 0);
        assert_eq!(clamp_percent(f32::NEG_INFINITY), 0);
        assert_eq!(clamp_percent(-12.5), 0);
        assert_eq!(clamp_percent(0.0), 0);
        assert_eq!(clamp_percent(34.6), 35);
        assert_eq!(clamp_percent(65.0), 65);
        assert_eq!(clamp_percent(100.0), 100);
        assert_eq!(clamp_percent(140.0), 100);
        assert_eq!(clamp_percent(f32::INFINITY), 100);

        assert_eq!(clamp_unit_percent(f32::NAN), 0);
        assert_eq!(clamp_unit_percent(-0.2), 0);
        assert_eq!(clamp_unit_percent(0.0), 0);
        assert_eq!(clamp_unit_percent(0.426), 43);
        assert_eq!(clamp_unit_percent(1.0), 100);
        assert_eq!(clamp_unit_percent(1.8), 100);
        assert_eq!(clamp_unit_percent(f32::INFINITY), 100);
    }

    #[test]
    fn meter_tone_thresholds_match_contract() {
        assert_eq!(meter_tone_for_percent(0), MeterTone::Warn);
        assert_eq!(meter_tone_for_percent(34), MeterTone::Warn);
        assert_eq!(meter_tone_for_percent(35), MeterTone::Notice);
        assert_eq!(meter_tone_for_percent(64), MeterTone::Notice);
        assert_eq!(meter_tone_for_percent(65), MeterTone::Good);
        assert_eq!(meter_tone_for_percent(100), MeterTone::Good);
    }

    #[test]
    fn format_body_weight_handles_normal_and_invalid_values() {
        assert_eq!(format_body_weight_kg(4.5), "4.5 kg");
        assert_eq!(format_body_weight_kg(4.54), "4.5 kg");
        assert_eq!(format_body_weight_kg(4.56), "4.6 kg");
        assert_eq!(format_body_weight_kg(0.0), "—");
        assert_eq!(format_body_weight_kg(-2.3), "—");
        assert_eq!(format_body_weight_kg(f32::NAN), "—");
        assert_eq!(format_body_weight_kg(f32::INFINITY), "—");
    }

    #[test]
    fn build_affect_channels_and_core_meters_format_chinese_labels() {
        let channels = build_affect_channels(0.72, 0.08, 1.4);
        assert_eq!(
            channels,
            [
                AffectChannelView {
                    label: "开心",
                    percent: 72
                },
                AffectChannelView {
                    label: "惊恐",
                    percent: 8
                },
                AffectChannelView {
                    label: "愤怒",
                    percent: 100
                },
            ]
        );

        let meters = build_core_meters(82.0, 50.0, 20.0, 95.0);
        assert_eq!(meters.len(), 4);
        assert_eq!(meters[0].label, "饱食度");
        assert_eq!(meters[0].tone, MeterTone::Good);
        assert_eq!(meters[0].status_text, "饱饱的");
        assert_eq!(meters[1].label, "水分");
        assert_eq!(meters[1].tone, MeterTone::Notice);
        assert_eq!(meters[1].status_text, "该喝点水了");
        assert_eq!(meters[2].label, "精力");
        assert_eq!(meters[2].tone, MeterTone::Warn);
        assert_eq!(meters[2].status_text, "想趴下打盹");
        assert_eq!(meters[3].label, "健康");
        assert_eq!(meters[3].tone, MeterTone::Good);
        assert_eq!(meters[3].status_text, "元气满满");
    }

    #[test]
    fn default_care_hint_and_view_contract_compose_cleanly() {
        let warn_meters = build_core_meters(80.0, 22.0, 70.0, 90.0);
        assert_eq!(
            default_care_hint(&warn_meters),
            "水分偏低，快去照顾一下吧。"
        );

        let notice_meters = build_core_meters(55.0, 75.0, 80.0, 90.0);
        assert_eq!(
            default_care_hint(&notice_meters),
            "饱食度稍有回落，有空记得补一补。"
        );

        let good_meters = build_core_meters(80.0, 85.0, 78.0, 92.0);
        let hint = default_care_hint(&good_meters);
        assert_eq!(hint, "状态很舒展，陪它待一会儿也不错。");

        let view = CatAttributesView {
            name: "小橘".to_string(),
            breed_label: "中华田园橘猫".to_string(),
            age_label: "1岁2个月".to_string(),
            personality_label: "温柔好奇".to_string(),
            ui_theme: "warm-paper".to_string(),
            mood_tone_label: "惬意".to_string(),
            mood_percent: clamp_percent(78.0),
            affect_label: "开心".to_string(),
            affect_channels: build_affect_channels(0.75, 0.05, 0.0),
            meters: good_meters,
            body_condition_label: "匀称".to_string(),
            body_weight_label: format_body_weight_kg(4.5),
            body_fat_percent: clamp_percent(32.0),
            muscle_percent: clamp_percent(68.0),
            care_hint: hint,
        };
        assert_eq!(view.body_weight_label, "4.5 kg");
        assert_eq!(view.affect_channels[0].label, "开心");
        assert_eq!(view.meters.len(), 4);
    }
}

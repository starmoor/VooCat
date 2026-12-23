//! 双层心情体系与公开属性快照：将慢变量长期心境 `MoodTone`、瞬时三元情绪 `Affect` 及体态分级 `BodyCondition` 汇聚为面向用户的只读视图。

use crate::affect::Affect;

use super::{Needs, clamp, sanitize_age};

/// 长期心境底色：由 `Needs` 慢变量稳定派生，与瞬时三元情绪 `Affect` 分层独立。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoodTone {
    /// 愉悦：身心状态充足且舒适。
    Delighted,
    /// 平静：整体稳定，暂无明显不适。
    Content,
    /// 倦怠：疲劳、饥饿或口渴偏高，需要适当照料。
    Weary,
    /// 低落：健康偏低或综合不适较重。
    Low,
}

impl MoodTone {
    /// 面向界面的中文标签。
    pub fn label(self) -> &'static str {
        match self {
            MoodTone::Delighted => "愉悦",
            MoodTone::Content => "平静",
            MoodTone::Weary => "倦怠",
            MoodTone::Low => "低落",
        }
    }

    /// 仅从慢速生理 `Needs` 派生长期心境，不掺杂瞬时 `Affect` 脉冲。
    pub fn from_needs(needs: &Needs) -> Self {
        let hunger = clamp(needs.hunger);
        let thirst = clamp(needs.thirst);
        let fatigue = clamp(needs.fatigue);
        let body_fat = clamp(needs.weight);
        let happiness = clamp(needs.happiness);
        let health = clamp(needs.health);

        let discomfort = (hunger.max(thirst) - 50.0).max(0.0) / 50.0 * 0.6
            + (fatigue - 50.0).max(0.0) / 50.0 * 0.4
            + (body_fat - 70.0).max(0.0) / 30.0 * 0.2
            + (50.0 - health).max(0.0) / 50.0 * 0.3;
        let mood_score = (happiness / 50.0 - 1.0 - discomfort).clamp(-1.0, 1.0);

        if health < 40.0 || mood_score <= -0.35 || happiness < 30.0 {
            MoodTone::Low
        } else if fatigue >= 70.0 || hunger >= 70.0 || thirst >= 70.0 {
            MoodTone::Weary
        } else if mood_score >= 0.30
            && happiness >= 65.0
            && fatigue < 50.0
            && hunger < 50.0
            && thirst < 50.0
            && health >= 65.0
        {
            MoodTone::Delighted
        } else {
            MoodTone::Content
        }
    }
}

/// 体态分级：综合体脂量（`Needs.weight`）与肌肉量（`Needs.muscle`）判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyCondition {
    /// 偏瘦：体脂较低。
    Lean,
    /// 匀称：体脂与肌肉均处于标准范围。
    Balanced,
    /// 精壮：体脂适中且肌肉量突出。
    Athletic,
    /// 圆润：体脂略高于标准。
    Plump,
    /// 胖嘟嘟：体脂偏高，需要多互动运动。
    Chubby,
}

impl BodyCondition {
    /// 面向界面的中文体态标签。
    pub fn label(self) -> &'static str {
        match self {
            BodyCondition::Lean => "偏瘦",
            BodyCondition::Balanced => "匀称",
            BodyCondition::Athletic => "精壮",
            BodyCondition::Plump => "圆润",
            BodyCondition::Chubby => "胖嘟嘟",
        }
    }

    /// 简短中文体态说明。
    pub fn describe(self) -> &'static str {
        match self {
            BodyCondition::Lean => "身形轻盈偏瘦，记得按时投喂",
            BodyCondition::Balanced => "体态匀称健康，继续保持",
            BodyCondition::Athletic => "线条紧实精力充沛，很结实",
            BodyCondition::Plump => "圆润可爱，可以适当多玩耍",
            BodyCondition::Chubby => "胖嘟嘟的有点超重，陪它动起来吧",
        }
    }

    /// 由体脂量与肌肉量判定体态（输入自动钳位至 `0.0..=100.0`，`NaN` 回落为 `50.0`）。
    pub fn from_body(body_fat: f32, muscle: f32) -> Self {
        let fat = clamp(body_fat);
        let mus = clamp(muscle);
        if fat >= 72.0 {
            BodyCondition::Chubby
        } else if fat >= 50.0 {
            BodyCondition::Plump
        } else if mus >= 60.0 && fat >= 18.0 {
            BodyCondition::Athletic
        } else if fat < 20.0 {
            BodyCondition::Lean
        } else {
            BodyCondition::Balanced
        }
    }
}

/// 面向 UI / 面板展示的公开属性快照（双层心情 + 状态条 + 成长体态 + 轻互动提示）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatAttributesSnapshot {
    /// 饱食度（`0.0..=100.0`，由 `100 - hunger` 转换）。
    pub satiety: f32,
    /// 水分（`0.0..=100.0`，由 `100 - thirst` 转换）。
    pub hydration: f32,
    /// 精力（`0.0..=100.0`，由 `100 - fatigue` 转换）。
    pub energy: f32,
    /// 健康度（`0.0..=100.0`）。
    pub health: f32,
    /// 心境底色数值（`0.0..=100.0`，对应 `Needs.happiness`）。
    pub happiness: f32,
    /// 长期心境分级。
    pub mood_tone: MoodTone,
    /// 瞬时三元情绪（已做区间与互斥校验）。
    pub affect: Affect,
    /// 瞬时主导情绪中文标签。
    pub affect_label: &'static str,
    /// 体脂量（`0.0..=100.0`，语义化映射 `Needs.weight`）。
    pub body_fat: f32,
    /// 肌肉量（`0.0..=100.0`）。
    pub muscle: f32,
    /// 估算体重（千克）。
    pub body_weight_kg: f32,
    /// 体态分级。
    pub body_condition: BodyCondition,
    /// 当前月龄（已做合法范围钳位）。
    pub age_months: f32,
    /// 温和的轻互动引导文案。
    pub care_hint: &'static str,
}

impl CatAttributesSnapshot {
    /// 从当前生理 `Needs`、瞬时情绪 `Affect` 与月龄构建公开快照。
    pub fn from_state(needs: &Needs, affect: Affect, age_months: f32) -> Self {
        let sanitized_needs = Needs {
            hunger: clamp(needs.hunger),
            thirst: clamp(needs.thirst),
            fatigue: clamp(needs.fatigue),
            weight: clamp(needs.weight),
            happiness: clamp(needs.happiness),
            health: clamp(needs.health),
            muscle: clamp(needs.muscle),
        };
        let affect = affect.sanitized();
        let age_months = sanitize_age(age_months);
        let mood_tone = MoodTone::from_needs(&sanitized_needs);
        let body_condition =
            BodyCondition::from_body(sanitized_needs.weight, sanitized_needs.muscle);
        let care_hint = pick_care_hint(&sanitized_needs, affect);

        Self {
            satiety: (100.0 - sanitized_needs.hunger).clamp(0.0, 100.0),
            hydration: (100.0 - sanitized_needs.thirst).clamp(0.0, 100.0),
            energy: (100.0 - sanitized_needs.fatigue).clamp(0.0, 100.0),
            health: sanitized_needs.health,
            happiness: sanitized_needs.happiness,
            mood_tone,
            affect,
            affect_label: affect.label(),
            body_fat: sanitized_needs.weight,
            muscle: sanitized_needs.muscle,
            body_weight_kg: sanitized_needs.body_weight_kg(),
            body_condition,
            age_months,
            care_hint,
        }
    }
}

fn pick_care_hint(needs: &Needs, affect: Affect) -> &'static str {
    if needs.health < 45.0 {
        "看起来不太舒服，多陪它静养恢复健康"
    } else if needs.hunger >= 70.0 {
        "肚子咕噜噜叫啦，快喂点小鱼干吧"
    } else if needs.thirst >= 70.0 {
        "有点口渴了，给它添些清水吧"
    } else if needs.fatigue >= 70.0 {
        "眼皮在打架，让它打个盹歇一歇"
    } else if needs.weight >= 72.0 {
        "圆滚滚的有点超重，陪它多玩耍动起来"
    } else if affect.fear >= 0.45 {
        "有点受惊了，轻声安抚摸摸头"
    } else if affect.anger >= 0.45 {
        "正炸着毛呢，先顺顺毛给点小零食"
    } else if needs.happiness < 40.0 {
        "心情有点低落，陪它逗逗猫棒吧"
    } else if needs.weight >= 55.0 {
        "体脂稍高，可以增加一点互动运动"
    } else if needs.weight < 18.0 {
        "偏瘦了一点，记得按时投喂补充营养"
    } else {
        "状态很棒，摸摸它打个招呼吧"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::DEFAULT_AGE_MONTHS;

    #[test]
    fn mood_tone_and_transient_affect_stay_layered_and_separate() {
        let happy_needs = Needs::default();
        let startled = Affect {
            joy: 0.0,
            fear: 0.85,
            anger: 0.60,
        };
        let snap = CatAttributesSnapshot::from_state(&happy_needs, startled, DEFAULT_AGE_MONTHS);
        assert_eq!(snap.mood_tone, MoodTone::Delighted);
        assert_eq!(snap.mood_tone.label(), "愉悦");
        assert_eq!(snap.affect_label, "惊怒");
        assert!((snap.satiety - 70.0).abs() < 1e-5);
        assert!((snap.hydration - 75.0).abs() < 1e-5);
        assert!((snap.energy - 80.0).abs() < 1e-5);

        let low_needs = Needs {
            health: 30.0,
            happiness: 25.0,
            ..Needs::default()
        };
        let brief_joy = Affect {
            joy: 0.9,
            fear: 0.0,
            anger: 0.0,
        };
        let low_snap = CatAttributesSnapshot::from_state(&low_needs, brief_joy, DEFAULT_AGE_MONTHS);
        assert_eq!(low_snap.mood_tone, MoodTone::Low);
        assert_eq!(low_snap.affect_label, "开心");

        let weary_needs = Needs {
            fatigue: 78.0,
            happiness: 60.0,
            ..Needs::default()
        };
        assert_eq!(MoodTone::from_needs(&weary_needs), MoodTone::Weary);

        let content_needs = Needs {
            happiness: 55.0,
            ..Needs::default()
        };
        assert_eq!(MoodTone::from_needs(&content_needs), MoodTone::Content);
    }

    #[test]
    fn body_condition_covers_all_five_tiers() {
        let cases = [
            (12.0, 25.0, BodyCondition::Lean, "偏瘦"),
            (30.0, 35.0, BodyCondition::Balanced, "匀称"),
            (30.0, 72.0, BodyCondition::Athletic, "精壮"),
            (58.0, 40.0, BodyCondition::Plump, "圆润"),
            (84.0, 50.0, BodyCondition::Chubby, "胖嘟嘟"),
        ];
        for (fat, muscle, expected, label) in cases {
            let cond = BodyCondition::from_body(fat, muscle);
            assert_eq!(cond, expected);
            assert_eq!(cond.label(), label);
            assert!(!cond.describe().is_empty());
        }
    }

    #[test]
    fn care_hint_follows_priority_order() {
        let calm = Affect::default();

        let sick = Needs {
            health: 35.0,
            hunger: 90.0,
            thirst: 90.0,
            ..Needs::default()
        };
        assert!(
            CatAttributesSnapshot::from_state(&sick, calm, 12.0)
                .care_hint
                .contains("静养")
        );

        let hungry = Needs {
            hunger: 75.0,
            thirst: 80.0,
            ..Needs::default()
        };
        assert!(
            CatAttributesSnapshot::from_state(&hungry, calm, 12.0)
                .care_hint
                .contains("小鱼干")
        );

        let thirsty = Needs {
            thirst: 76.0,
            fatigue: 85.0,
            ..Needs::default()
        };
        assert!(
            CatAttributesSnapshot::from_state(&thirsty, calm, 12.0)
                .care_hint
                .contains("清水")
        );

        let tired = Needs {
            fatigue: 82.0,
            weight: 85.0,
            ..Needs::default()
        };
        assert!(
            CatAttributesSnapshot::from_state(&tired, calm, 12.0)
                .care_hint
                .contains("打个盹")
        );

        let chubby = Needs {
            weight: 80.0,
            ..Needs::default()
        };
        assert!(
            CatAttributesSnapshot::from_state(&chubby, calm, 12.0)
                .care_hint
                .contains("超重")
        );

        let scared = Affect {
            joy: 0.0,
            fear: 0.7,
            anger: 0.6,
        };
        assert!(
            CatAttributesSnapshot::from_state(&Needs::default(), scared, 12.0)
                .care_hint
                .contains("安抚")
        );

        assert!(
            CatAttributesSnapshot::from_state(&Needs::default(), calm, 12.0)
                .care_hint
                .contains("状态很棒")
        );
    }

    #[test]
    fn non_finite_inputs_clamp_safely() {
        let wild_needs = Needs {
            hunger: f32::NAN,
            thirst: f32::INFINITY,
            fatigue: f32::NEG_INFINITY,
            weight: f32::NAN,
            happiness: f32::INFINITY,
            health: f32::NEG_INFINITY,
            muscle: f32::NAN,
        };
        let wild_affect = Affect {
            joy: f32::NAN,
            fear: f32::INFINITY,
            anger: f32::NEG_INFINITY,
        };
        let snap = CatAttributesSnapshot::from_state(&wild_needs, wild_affect, f32::NAN);

        assert_eq!(snap.satiety, 50.0);
        assert_eq!(snap.hydration, 0.0);
        assert_eq!(snap.energy, 100.0);
        assert_eq!(snap.body_fat, 50.0);
        assert_eq!(snap.happiness, 100.0);
        assert_eq!(snap.health, 0.0);
        assert_eq!(snap.muscle, 50.0);
        assert!(snap.body_weight_kg.is_finite());
        assert_eq!(snap.affect, Affect::default());
        assert_eq!(snap.affect_label, "平静");
        assert_eq!(snap.age_months, DEFAULT_AGE_MONTHS);
        assert_eq!(snap.mood_tone, MoodTone::Low);
    }
}

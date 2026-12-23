//! 猫咪属性面板运行时视图桥接：将 `World::cat_attributes_snapshot()` 组装为跨平台 `CatAttributesView`。

use whisker_core::{stats::format_age, world::World};
use whisker_platform::cat_attributes::{
    CatAttributesView, build_affect_channels, build_core_meters, clamp_percent,
    format_body_weight_kg,
};

/// 从内核 `World` 的公开只读属性快照与档案展示文案组装跨平台 `CatAttributesView`。
pub fn build_cat_attributes_view(
    world: &World,
    name: &str,
    breed_label: &str,
    personality_label: &str,
    ui_theme: &str,
) -> CatAttributesView {
    let snap = world.cat_attributes_snapshot();
    CatAttributesView {
        name: name.to_string(),
        breed_label: breed_label.to_string(),
        age_label: format_age(snap.age_months),
        personality_label: personality_label.to_string(),
        ui_theme: ui_theme.to_string(),
        mood_tone_label: snap.mood_tone.label().to_string(),
        mood_percent: clamp_percent(snap.happiness),
        affect_label: snap.affect_label.to_string(),
        affect_channels: build_affect_channels(
            snap.affect.joy,
            snap.affect.fear,
            snap.affect.anger,
        ),
        meters: build_core_meters(snap.satiety, snap.hydration, snap.energy, snap.health),
        body_condition_label: snap.body_condition.label().to_string(),
        body_weight_label: format_body_weight_kg(snap.body_weight_kg),
        body_fat_percent: clamp_percent(snap.body_fat),
        muscle_percent: clamp_percent(snap.muscle),
        care_hint: snap.care_hint.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use whisker_core::{
        affect::AffectChannel,
        geom::{Point, Rect},
        rig::DEFAULT_WEIGHT,
        stats::{DEFAULT_AGE_MONTHS, Needs},
        world::{DebugPatch, World},
    };
    use whisker_platform::cat_attributes::MeterTone;

    use super::*;

    fn standard_world() -> World {
        let mut world = World::new(
            Point::new(200, 752),
            Point::new(192, 288),
            Rect::new(0, 0, 1920, 1040),
            7,
        );
        apply_needs(&mut world, Needs::default(), DEFAULT_AGE_MONTHS);
        world
    }

    fn apply_needs(world: &mut World, needs: Needs, age_months: f32) {
        world.apply_debug_patch(DebugPatch {
            needs,
            personality: world.personality(),
            age_months,
            pos: None,
            overrides: world.debug_overrides(),
        });
    }

    #[test]
    fn builds_default_cat_attributes_view_with_expected_fields() {
        let world = standard_world();
        let view = crate::runtime::helpers::build_cat_attributes_view(
            &world,
            "小橘",
            "橘猫",
            "温柔好奇",
            "warm-paper",
        );

        assert_eq!(view.name, "小橘");
        assert_eq!(view.breed_label, "橘猫");
        assert_eq!(view.age_label, format_age(DEFAULT_AGE_MONTHS));
        assert_eq!(view.personality_label, "温柔好奇");
        assert_eq!(view.ui_theme, "warm-paper");
        assert_eq!(view.mood_tone_label, "愉悦");
        assert_eq!(view.mood_percent, clamp_percent(Needs::default().happiness));
        assert_eq!(view.affect_label, "平静");
        assert_eq!(view.affect_channels[0].label, "开心");
        assert_eq!(view.affect_channels[1].label, "惊恐");
        assert_eq!(view.affect_channels[2].label, "愤怒");
        assert_eq!(view.affect_channels[0].percent, 0);
        assert_eq!(view.affect_channels[1].percent, 0);
        assert_eq!(view.affect_channels[2].percent, 0);

        assert_eq!(view.meters.len(), 4);
        assert_eq!(view.meters[0].label, "饱食度");
        assert_eq!(view.meters[1].label, "水分");
        assert_eq!(view.meters[2].label, "精力");
        assert_eq!(view.meters[3].label, "健康");
        for meter in &view.meters {
            assert_eq!(meter.tone, MeterTone::Good);
        }

        assert_eq!(view.body_condition_label, "匀称");
        assert!(view.body_weight_label.ends_with(" kg"));
        assert_eq!(view.body_fat_percent, clamp_percent(DEFAULT_WEIGHT));
        assert_eq!(view.muscle_percent, clamp_percent(Needs::default().muscle));
        assert!(view.care_hint.contains("状态很棒"));
    }

    #[test]
    fn maps_hunger_and_fatigue_warning_states_with_matching_care_hints() {
        let mut hungry_world = standard_world();
        apply_needs(
            &mut hungry_world,
            Needs {
                hunger: 82.0,
                ..Needs::default()
            },
            DEFAULT_AGE_MONTHS,
        );
        let hungry_view =
            build_cat_attributes_view(&hungry_world, "小橘", "橘猫", "贪吃", "warm-paper");
        assert_eq!(hungry_view.meters[0].label, "饱食度");
        assert_eq!(hungry_view.meters[0].percent, 18);
        assert_eq!(hungry_view.meters[0].tone, MeterTone::Warn);
        assert!(hungry_view.care_hint.contains("小鱼干"));

        let mut tired_world = standard_world();
        apply_needs(
            &mut tired_world,
            Needs {
                fatigue: 85.0,
                ..Needs::default()
            },
            DEFAULT_AGE_MONTHS,
        );
        let tired_view =
            build_cat_attributes_view(&tired_world, "小橘", "橘猫", "慵懒", "night-slate");
        assert_eq!(tired_view.meters[2].label, "精力");
        assert_eq!(tired_view.meters[2].percent, 15);
        assert_eq!(tired_view.meters[2].tone, MeterTone::Warn);
        assert!(tired_view.care_hint.contains("打个盹"));
        assert_eq!(tired_view.ui_theme, "night-slate");
    }

    #[test]
    fn reflects_joy_fear_and_anger_impulses_independently_from_mood_tone() {
        let mut joy_world = standard_world();
        joy_world.apply_affect_impulse(AffectChannel::Joy, 0.90);
        let joy_view = build_cat_attributes_view(&joy_world, "小橘", "橘猫", "活泼", "warm-paper");
        assert_eq!(joy_view.affect_label, "开心");
        assert!(joy_view.affect_channels[0].percent >= 85);
        assert_eq!(joy_view.mood_tone_label, "愉悦");

        let mut fear_world = standard_world();
        fear_world.apply_affect_impulse(AffectChannel::Fear, 0.85);
        let fear_view =
            build_cat_attributes_view(&fear_world, "小橘", "橘猫", "警觉", "warm-paper");
        assert_eq!(fear_view.affect_label, "惊恐");
        assert!(fear_view.affect_channels[1].percent >= 80);
        assert_eq!(fear_view.mood_tone_label, "愉悦");
        assert!(fear_view.care_hint.contains("安抚"));

        let mut anger_world = standard_world();
        anger_world.apply_affect_impulse(AffectChannel::Anger, 0.85);
        let anger_view =
            build_cat_attributes_view(&anger_world, "小橘", "橘猫", "傲娇", "warm-paper");
        assert_eq!(anger_view.affect_label, "愤怒");
        assert!(anger_view.affect_channels[2].percent >= 80);
        assert_eq!(anger_view.mood_tone_label, "愉悦");
        assert!(anger_view.care_hint.contains("顺顺毛"));
    }

    #[test]
    fn reflects_athletic_and_chubby_body_conditions_and_percentages() {
        let mut athletic_world = standard_world();
        apply_needs(
            &mut athletic_world,
            Needs {
                weight: 30.0,
                muscle: 82.0,
                ..Needs::default()
            },
            24.0,
        );
        let athletic_view =
            build_cat_attributes_view(&athletic_world, "阿健", "狸花猫", "矫健", "warm-paper");
        assert_eq!(athletic_view.body_condition_label, "精壮");
        assert_eq!(athletic_view.body_fat_percent, 30);
        assert_eq!(athletic_view.muscle_percent, 82);
        assert!(athletic_view.body_weight_label.ends_with(" kg"));

        let mut chubby_world = standard_world();
        apply_needs(
            &mut chubby_world,
            Needs {
                weight: 85.0,
                muscle: 40.0,
                ..Needs::default()
            },
            24.0,
        );
        let chubby_view =
            build_cat_attributes_view(&chubby_world, "胖橘", "橘猫", "贪吃", "warm-paper");
        assert_eq!(chubby_view.body_condition_label, "胖嘟嘟");
        assert_eq!(chubby_view.body_fat_percent, 85);
        assert_eq!(chubby_view.muscle_percent, 40);
        assert!(chubby_view.care_hint.contains("超重"));
    }
}

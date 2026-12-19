//! 命名姿态元数据：默认多帧条带采样时长、退出演出主题与互动扩展道具映射。

use whisker_core::pose::PoseVariant;

/// 供 `voocat render --pose <名> --frames N` 使用的默认采样总时长（秒）。
pub(in super::super) fn default_span_secs(name: &str) -> f32 {
    match name {
        "walk" => 0.85,
        "chase" => 0.60,
        "dart" => 0.45,
        "stretch" => 2.2,
        "stretch-bow" => PoseVariant::StretchBow.default_span_secs(),
        "sleep-loaf" => PoseVariant::SleepLoaf.default_span_secs(),
        "pounce" => 0.80,
        "groom" | "groom-hind" => 2.8,
        "yawn" => 1.4,
        "yawn-big" => PoseVariant::YawnBig.default_span_secs(),
        "pet-nuzzle" => PoseVariant::PetNuzzle.default_span_secs(),
        "knead-bliss" => PoseVariant::KneadBliss.default_span_secs(),
        "watch-crouch" => PoseVariant::WatchCrouch.default_span_secs(),
        "greet-blink" => PoseVariant::GreetBlink.default_span_secs(),
        "type-sleepy" => PoseVariant::TypeSleepy.default_span_secs(),
        "held-long" => PoseVariant::HeldLong.default_span_secs(),
        "struggle" => 1.1,
        "window-peek" => 2.0,
        "type" => 0.90,
        "knead" => 1.90,
        "eat" | "drink" => 1.40,
        "yarn" | "treat-fish" => 1.20,
        "scratch" | "treat-tube" => 1.30,
        "peek-box" => 1.40,
        "peek-box-swat" => 0.90,
        "peek-box-pop" => 1.00,
        "depart" | "depart-bed" | "depart-box" => 1.35,
        "dizzy" => 2.4,
        _ => 1.0,
    }
}

/// 若命名姿态对应退出演出主题（`depart` / `depart-bed` / `depart-box`），返回对应主题。
pub(in super::super) fn depart_theme(name: &str) -> Option<whisker_core::depart::DepartTheme> {
    match name {
        "depart" => Some(whisker_core::depart::DepartTheme::Door),
        "depart-bed" => Some(whisker_core::depart::DepartTheme::CatBed),
        "depart-box" => Some(whisker_core::depart::DepartTheme::CardboardBox),
        _ => None,
    }
}

/// 若命名姿态对应互动扩展道具（`eat` / `drink` / `yarn` / `scratch`），返回对应 `PropKind`。
pub(in super::super) fn interactive_prop_kind(
    name: &str,
) -> Option<whisker_core::stage_prop::PropKind> {
    use whisker_core::stage_prop::PropKind;
    match name {
        "eat" => Some(PropKind::FoodBowl),
        "drink" => Some(PropKind::WaterBowl),
        "yarn" => Some(PropKind::YarnBall),
        "scratch" => Some(PropKind::ScratchPost),
        "treat-fish" => Some(PropKind::TreatFish),
        "treat-tube" => Some(PropKind::TreatTube),
        _ => None,
    }
}

/// 若命名姿态对应「钻纸箱躲猫猫」三段演出态，返回 `(stage, default_t_sec)`。
pub(in super::super) fn peek_box_stage(
    name: &str,
) -> Option<(whisker_core::stage_prop::PeekBoxStage, f32)> {
    use whisker_core::stage_prop::PeekBoxStage;
    match name {
        "peek-box" => Some((PeekBoxStage::Hide, 0.35)),
        "peek-box-swat" => Some((PeekBoxStage::Swat, 0.45)),
        "peek-box-pop" => Some((PeekBoxStage::Pop, 0.35)),
        _ => None,
    }
}

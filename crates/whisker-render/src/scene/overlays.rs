//! 整窗合成叠加层参数定义：序列帧、激光、氛围、毛线球、微天气、肉垫爪印、暖绒猫窝、小水碗与外观风格。

use super::{
    breathing_aura::BreathingAuraOverlay, christmas_tree::ChristmasTreeOverlay,
    desk_plant::DeskPlantOverlay, focus_guard::FocusGuardSpec, focus_ring::FocusRingOverlay,
    pomodoro_capsule::PomodoroCapsuleSpec, water_bowl::WaterBowlOverlay,
};
use crate::{bubble::BubbleSkin, cat, stage_prop};

/// 运行时序列帧形象包叠加参数（命中行为键时替代矢量猫体绘制，未命中时回落矢量骨架）。
#[derive(Debug, Clone, Copy)]
pub struct SpriteOverlay<'a> {
    pub pack: &'a crate::sprite_pack::SpritePack,
    pub behavior_key: &'a str,
    pub phase: f32,
}

/// 整窗场景内叠加的激光红点与扑击落地尘土参数（坐标均为 `192×288` 整窗逻辑画布坐标）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LaserOverlay {
    pub dot: Option<cat::LaserDotStyle>,
    pub dust: Option<cat::PounceDustStyle>,
}

/// 整窗场景内叠加的氛围情绪粒子参数（锚点位于 `192×192` 猫逻辑画布安全区，合成在猫身氛围层、气泡之下）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientOverlay {
    pub style: cat::AmbientFxStyle,
}

/// 整窗场景内叠加的可拨动滚动毛线球参数（坐标为 `192×288` 整窗逻辑画布坐标，绘制在前景道具层）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YarnOverlay {
    pub style: stage_prop::RollingYarnStyle,
}

/// 整窗场景内叠加的桌面微天气视觉层参数（锚定 `192×192` 猫画布安全区，合成在猫身氛围层、气泡之下）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherOverlay {
    pub style: cat::WeatherFxStyle,
}

/// 整窗场景内叠加的地面「踩踩肉垫印」淡出微特效参数（绘制在猫身下层地面区，不遮挡猫脸与气泡）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PawprintsOverlay {
    pub style: cat::PawprintsStyle,
}

/// 整窗场景内叠加的桌面「暖绒猫窝」分层渲染参数（后壁绘于猫身下层，前缘护边绘于猫身前层、气泡之下）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CozyNestOverlay {
    pub style: cat::CozyNestStyle,
}

/// 整窗场景内叠加的环境互动微特效参数（晒太阳暖光斑位于猫身下层，猫抓板木屑动线位于猫身前层、气泡之下）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ActivityOverlay {
    pub sunbath: Option<cat::SunbathGlowStyle>,
    pub scratch: Option<cat::ScratchSparksStyle>,
}

/// 扩展版环境互动叠加槽位（在 `ActivityOverlay` 基础上补齐肉垫印、暖绒猫窝、小水碗、呼吸光环、专注弧与桌面绿植，保持既有构造兼容）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ExtendedActivityOverlay {
    pub sunbath: Option<cat::SunbathGlowStyle>,
    pub scratch: Option<cat::ScratchSparksStyle>,
    pub pawprints: Option<PawprintsOverlay>,
    pub cozy_nest: Option<CozyNestOverlay>,
    pub water_bowl: Option<WaterBowlOverlay>,
    pub breathing_aura: Option<BreathingAuraOverlay>,
    pub focus_ring: Option<FocusRingOverlay>,
    pub desk_plant: Option<DeskPlantOverlay>,
}

impl From<ActivityOverlay> for ExtendedActivityOverlay {
    fn from(base: ActivityOverlay) -> Self {
        Self {
            sunbath: base.sunbath,
            scratch: base.scratch,
            pawprints: None,
            cozy_nest: None,
            water_bowl: None,
            breathing_aura: None,
            focus_ring: None,
            desk_plant: None,
        }
    }
}

/// 整窗外观风格参数：气泡微边框皮肤（ID-70）与深夜护眼月光柔化强度（ID-72）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneStyle {
    /// 气泡皮肤（默认纯白云朵，与既有渲染 0-diff）。
    pub bubble_skin: BubbleSkin,
    /// 月光柔化强度 `0.0..=1.0`（`<= 0.0` 时严格 no-op，0-diff）。
    pub moonlight_strength: f32,
}

impl Default for SceneStyle {
    fn default() -> Self {
        Self {
            bubble_skin: BubbleSkin::Default,
            moonlight_strength: 0.0,
        }
    }
}

/// 整窗可选扩展前端叠层（默认全 `None`，保持既有路径 0-diff 且不破坏 `ExtendedActivityOverlay` 穷举构造）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SceneOverlays {
    /// 番茄钟「极简读数胶囊」（位于猫画布右下安全角，与左上 `focus_ring` 互不冲突）。
    pub pomodoro_capsule: Option<PomodoroCapsuleSpec>,
    /// 趣味闲置微剧场特效（打呼噜吹泡泡 / 盘旋小飞虫，位于猫身安全区、气泡之下）。
    pub idle_theater: Option<cat::IdleTheaterSpec>,
    /// 番茄钟专注站岗「小盾牌」角标（位于猫画布左下安全角，与 `focus_ring` / `pomodoro_capsule` 互不冲突）。
    pub focus_guard: Option<FocusGuardSpec>,
    /// 照顾仪式感与无弹窗馋嘴轻信号微特效（抖水甩毛水珠 / 擦身柔云 / 馋嘴微星，位于猫身安全区、气泡之下）。
    pub ritual_fx: Option<cat::RitualFxSpec>,
    /// 纪念日/里程碑轻庆祝彩屑特效（四色小彩屑与微星，位于猫身安全区、气泡之下）。
    pub celebration: Option<cat::CelebrationFxSpec>,
    /// 四情绪拟猫声谱伴随微光（问候/依恋/轻哼/俏皮，位于猫耳旁安全区、气泡之下）。
    pub mood_spark: Option<cat::MoodSparkSpec>,
    /// 午间小憩与晚安仪式柔光（斜阳柔弧 / 弯月微星，位于猫画布左上安全区、气泡之下）。
    pub wind_down_glow: Option<cat::WindDownGlowSpec>,
    /// 睡前晚安小台灯暖光（呼吸感暖橙光晕与奶黄灯罩，位于猫画布右侧桌面安全区、气泡之下）。
    pub night_lamp: Option<cat::NightLampSpec>,
    /// 休息提醒温水杯热气微图标（奶油白陶瓷杯与飘动热气，位于猫画布左侧桌面安全区、气泡之下）。
    pub rest_cup: Option<cat::RestCupSpec>,
    /// 久坐舒展弧光微特效（左右对称薄荷奶油双弧线与微星，居中环绕猫身安全区、气泡之下）。
    pub stretch_arc: Option<cat::StretchArcSpec>,
    /// 晨光叶尖晨露微光（薄荷叶尖、浅蓝白水滴与十字微芒，位于猫画布左侧安全区、气泡之下）。
    pub dew_drop: Option<cat::DewDropSpec>,
    /// 晨光早安小太阳微芒（地平线柔雾小弧、暖桃金半圆日轮与五道律动短光芒，位于猫画布右侧安全区、气泡之下）。
    pub morning_sun: Option<cat::MorningSunSpec>,
    /// 平安夜迷你圣诞树叠层（位于猫画布安全侧方桌面区、气泡之下，默认 `None` 保持 0-diff）。
    pub christmas_tree: Option<ChristmasTreeOverlay>,
}

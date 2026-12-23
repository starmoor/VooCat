//! 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。
//! 子模块导航：气泡字号自适应、定位与贴片辅助见 `scene/bubble.rs`；整窗合成核心与安全区辅助见 `scene/compose.rs`；序列帧替换叠加层与窗口局部遮挡应用见 `scene/layers.rs`；叠加参数结构体见 `scene/overlays.rs`；桌面小水碗见 `scene/water_bowl.rs`；呼吸引导光环见 `scene/breathing_aura.rs`；番茄钟进度弧角标见 `scene/focus_ring.rs`；专注站岗小盾牌见 `scene/focus_guard.rs`；番茄钟极简读数胶囊见 `scene/pomodoro_capsule.rs`；桌面绿植盆栽见 `scene/desk_plant.rs`；平安夜迷你圣诞树见 `scene/christmas_tree.rs`；今日陪伴高光贴纸卡见 `scene/highlight_card.rs`。

use std::io;

#[cfg(test)]
use whisker_core::pose::{CAT_TOP, SCENE_SIZE};
use whisker_core::{behavior::WindowOccluder, onboard::OnboardVisual, pose::Pose, rig::RigPose};

use crate::{
    bubble::{BubbleHit, BubbleKind, BubbleRect, SpeechBubble},
    cat::Look,
    text::Font,
};
#[cfg(test)]
use crate::{cat, stage_prop};

mod breathing_aura;
mod bubble;
mod christmas_tree;
mod compose;
mod desk_plant;
mod focus_guard;
mod focus_ring;
mod highlight_card;
mod layers;
mod overlays;
mod pomodoro_capsule;
mod water_bowl;
pub use breathing_aura::{BreathingAuraOverlay, BreathingAuraPhase};
#[cfg(test)]
use bubble::{BUBBLE_MARGIN, bubble_top};
pub use christmas_tree::{ChristmasTreeOverlay, draw_christmas_tree};
pub use desk_plant::{DeskPlantOverlay, DeskPlantVisualStage};
pub use focus_guard::{FOCUS_GUARD_CENTER, FocusGuardSpec, draw_focus_guard, draw_focus_guard_at};
pub use focus_ring::{FocusRingMode, FocusRingOverlay};
pub use highlight_card::{
    HIGHLIGHT_CARD_LOGICAL_SIZE, HIGHLIGHT_CARD_SCALE, HighlightCardData, render_highlight_card,
};
pub use overlays::{
    ActivityOverlay, AmbientOverlay, CozyNestOverlay, ExtendedActivityOverlay, LaserOverlay,
    PawprintsOverlay, SceneOverlays, SceneStyle, SpriteOverlay, WeatherOverlay, YarnOverlay,
};
pub use pomodoro_capsule::{
    POMODORO_CAPSULE_RECT, PomodoroCapsulePhase, PomodoroCapsuleSpec, draw_pomodoro_capsule,
    draw_pomodoro_capsule_at,
};
pub use water_bowl::{WaterBowlOverlay, WaterBowlVisualPhase};
#[cfg(test)]
use whisker_core::behavior::OccluderStyle;

/// 窗后阴影穿行模式下的默认轮廓透明度倍率（约 24%，模拟窗帘后淡影）。
pub const SHADOW_OCCLUDER_ALPHA: f32 = 0.24;
/// 窗后阴影「深体浅边」样式（`ShadowStyle::NeutralHalo`）的主体默认透明度倍率。
pub const SHADOW_NEUTRAL_ALPHA: f32 = 0.26;

pub use crate::canvas::ShadowStyle;

/// 画好的整窗。
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub frame: crate::frame::Frame,
    /// 气泡尾巴尖的逻辑坐标，没有气泡时是 None。
    pub bubble_tail: Option<(f32, f32)>,
    /// 气泡主体在 `192×288` 逻辑画布内的命中矩形（不含向下尾巴），没有气泡时是 None。
    pub bubble_rect: Option<BubbleRect>,
    /// 气泡内可点击动作按钮在 `192×288` 逻辑画布内的命中矩形列表。
    pub bubble_actions: Vec<BubbleHit>,
}

/// 画一整窗：猫加上它此刻说的话。没有话或没有字体就只有猫，窗口的大小不变。
/// 运行时的每一帧都从这里出，所以窗口始终是整窗那么大，说话时猫不会上下跳。
pub fn render(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_with_onboard(pose, look, speech, None, font, scale)
}

/// 画一整窗，并叠加首次开箱道具（包裹、鱼形铭牌、天线星芒与信号波纹）。
pub fn render_with_onboard(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    let rig = RigPose::from_pose(pose);
    render_rig_with_onboard(&rig, look, speech, onboard, font, scale)
}

/// 按连续骨骼姿态画一整窗。
pub fn render_rig(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_rig_with_onboard(rig, look, speech, None, font, scale)
}

/// 按连续骨骼姿态画一整窗，并叠加首次开箱道具（包裹、鱼形铭牌、天线星芒与信号波纹）。
pub fn render_rig_with_onboard(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_rig_with_onboard_and_occluder(rig, look, speech, onboard, font, scale, None)
}

/// 按连续骨骼姿态画一整窗，并在画完猫、贴气泡前按窗口局部遮挡矩形清零或淡化被遮挡躯干。
pub fn render_rig_with_onboard_and_occluder(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluder: Option<WindowOccluder>,
) -> io::Result<Scene> {
    let slice = occluder.as_slice();
    render_rig_with_onboard_and_occluders(rig, look, speech, onboard, font, scale, slice)
}

/// 按连续骨骼姿态画一整窗，并在画完猫、贴气泡前一次性应用多个窗口局部遮挡矩形（阴影按并集计算）。
pub fn render_rig_with_onboard_and_occluders(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
) -> io::Result<Scene> {
    let bubble = speech.map(|text| SpeechBubble::new(text, BubbleKind::Passive));
    render_rig_with_speech(rig, look, bubble, onboard, font, scale, occluders)
}

/// 按连续骨骼姿态画一整窗，并指定发言气泡交互档位（不含开箱道具）。
pub fn render_rig_with_bubble_kind(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    kind: BubbleKind,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    let bubble = speech.map(|text| SpeechBubble::new(text, kind));
    render_rig_with_speech(rig, look, bubble, None, font, scale, &[])
}

/// 按连续骨骼姿态画一整窗，支持指定三档发言气泡、开箱道具与多个窗口局部遮挡矩形。
pub fn render_rig_with_speech(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
) -> io::Result<Scene> {
    render_rig_with_speech_and_shadow(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        ShadowStyle::Dark,
    )
}

/// 按连续骨骼姿态画一整窗，并允许显式选择窗后阴影样式（`ShadowStyle::Dark` / `NeutralHalo`）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_speech_and_shadow(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
) -> io::Result<Scene> {
    render_rig_with_sprite(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持可选 `SpriteOverlay` 序列帧替换（未命中行为键时 100% 回落矢量骨架）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_sprite(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
) -> io::Result<Scene> {
    render_rig_with_sprite_and_laser(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持可选序列帧替换与激光红点/扑击尘土特效叠加（`laser = None` 时与既有路径完全一致）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_sprite_and_laser(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
) -> io::Result<Scene> {
    render_rig_with_overlays(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持可选序列帧替换、激光叠加与氛围情绪粒子叠加（`ambient = None` 时与既有路径完全一致）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_overlays(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
) -> io::Result<Scene> {
    render_rig_with_scene_overlays(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持序列帧、激光、氛围粒子与前景滚动毛线球全量叠加槽位（`yarn = None` 时与既有路径完全一致）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_scene_overlays(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
) -> io::Result<Scene> {
    render_rig_with_weather_and_overlays(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        yarn,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持序列帧、激光、氛围粒子、滚动毛线球与桌面微天气叠加（`weather = None` 时与既有路径完全一致）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_weather_and_overlays(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
    weather: Option<WeatherOverlay>,
) -> io::Result<Scene> {
    render_rig_with_all_overlays(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        yarn,
        weather,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持全量叠加槽位（含晒太阳暖光斑与猫抓板木屑动线；`activity = None` 时与既有路径完全一致）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_all_overlays(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
    weather: Option<WeatherOverlay>,
    activity: Option<ActivityOverlay>,
) -> io::Result<Scene> {
    render_rig_with_extended_overlays(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        yarn,
        weather,
        activity.map(Into::into),
    )
}

/// 按连续骨骼姿态画一整窗，支持扩展环境互动叠加（晒太阳光斑、地面肉垫印、前后双层暖绒猫窝、猫抓板木屑与小水碗）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_extended_overlays(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
    weather: Option<WeatherOverlay>,
    activity: Option<ExtendedActivityOverlay>,
) -> io::Result<Scene> {
    render_rig_with_style(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        yarn,
        weather,
        activity,
        SceneStyle::default(),
    )
}

/// 按连续骨骼姿态画一整窗，支持全量叠加槽位、气泡皮肤与深夜月光柔化后处理。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_style(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
    weather: Option<WeatherOverlay>,
    activity: Option<ExtendedActivityOverlay>,
    scene_style: SceneStyle,
) -> io::Result<Scene> {
    render_rig_with_scene_overlays_ext(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        yarn,
        weather,
        activity,
        scene_style,
        SceneOverlays::default(),
    )
}

/// 按连续骨骼姿态画一整窗，支持全量叠加槽位、外观风格及可选扩展叠层 `SceneOverlays`（含番茄钟极简读数胶囊）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_scene_overlays_ext(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
    laser: Option<LaserOverlay>,
    ambient: Option<AmbientOverlay>,
    yarn: Option<YarnOverlay>,
    weather: Option<WeatherOverlay>,
    activity: Option<ExtendedActivityOverlay>,
    scene_style: SceneStyle,
    overlays: SceneOverlays,
) -> io::Result<Scene> {
    compose::compose_scene(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        sprite,
        laser,
        ambient,
        yarn,
        weather,
        activity,
        scene_style,
        overlays,
    )
}

#[cfg(test)]
mod tests;

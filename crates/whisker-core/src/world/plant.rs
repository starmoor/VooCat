//! 「桌面小花盆 / 每日浇水小绿芽」纯内核微养成状态机（ID-79）：五档成长阶梯、浇水欢快脉动、随风微摇相位、静默门控与道具锚点安全复位。

use crate::affect::AffectChannel;

use super::*;

/// 浇水后欢快脉动衰减总时长（毫秒）。
pub const PLANT_WATERED_PULSE_MS: u64 = 1_800;
/// 小花盆微风摇曳周期（毫秒）。
pub const PLANT_SWAY_PERIOD_MS: u64 = 4_200;
/// 浇水后温和提示气泡时长（毫秒）。
const PLANT_SPEAK_MS: u64 = 3_200;
/// 默认小花盆相对猫咪窗口锚点的逻辑像素偏移 `(dx, dy)`。
const PLANT_DEFAULT_OFFSET_PX: (f32, f32) = (-44.0, 0.0);

/// 桌面小花盆五档成长阶段（按累计浇水次数确定性进阶）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlantStage {
    /// `0` 次浇水：刚埋下小种子/小幼苗。
    #[default]
    Seedling,
    /// `1..=2` 次浇水：冒出嫩绿小芽。
    Sprout,
    /// `3..=5` 次浇水：舒展两三片绿叶。
    Leafy,
    /// `6..=9` 次浇水：顶出含苞小花蕾。
    Budding,
    /// `>= 10` 次浇水：绽放温暖小花朵。
    Blooming,
}

impl PlantStage {
    /// 稳定协议字符串标签（`seedling|sprout|leafy|budding|blooming`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Seedling => "seedling",
            Self::Sprout => "sprout",
            Self::Leafy => "leafy",
            Self::Budding => "budding",
            Self::Blooming => "blooming",
        }
    }

    /// 按累计浇水次数确定性映射成长阶段。
    pub const fn from_waterings(waterings: u16) -> Self {
        match waterings {
            0 => Self::Seedling,
            1..=2 => Self::Sprout,
            3..=5 => Self::Leafy,
            6..=9 => Self::Budding,
            _ => Self::Blooming,
        }
    }
}

/// 供 `pet-art`、`win-ui` 与控制面直连的只读小花盆状态快照（所有浮点字段严格有限且钳位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlantSnapshot {
    pub active: bool,
    pub stage: PlantStage,
    pub waterings: u16,
    /// 微风摇曳归一化相位（`0.0..=1.0`）。
    pub sway_phase: f32,
    /// 相对猫咪窗口或桌面的逻辑像素偏移 `(dx, dy)`。
    pub anchor_offset_px: (f32, f32),
    /// 浇水后欢快脉动强度（`0.0..=1.0`，1.8s 内平滑衰减归零）。
    pub watered_pulse: f32,
}

/// `World` 内部持有的小花盆微养成状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct PlantState {
    active: bool,
    waterings: u16,
    sway_phase: f32,
    anchor_offset_px: (f32, f32),
    watered_pulse: f32,
    anchor: Option<Point>,
}

impl Default for PlantState {
    fn default() -> Self {
        Self::new()
    }
}

impl PlantState {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            waterings: 0,
            sway_phase: 0.0,
            anchor_offset_px: PLANT_DEFAULT_OFFSET_PX,
            watered_pulse: 0.0,
            anchor: None,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn watered_pulse_active(&self) -> bool {
        self.active && self.watered_pulse > 0.01
    }

    pub(super) fn anchor(&self) -> Option<Point> {
        self.anchor
    }

    pub(super) fn set_anchor(&mut self, anchor: Point) {
        self.anchor = Some(anchor);
        self.anchor_offset_px = PLANT_DEFAULT_OFFSET_PX;
        if !self.watered_pulse.is_finite() {
            self.watered_pulse = 0.0;
        }
        if !self.sway_phase.is_finite() {
            self.sway_phase = 0.0;
        }
    }

    fn safe_offset(&self) -> (f32, f32) {
        let dx = if self.anchor_offset_px.0.is_finite() {
            self.anchor_offset_px.0.clamp(-240.0, 240.0)
        } else {
            PLANT_DEFAULT_OFFSET_PX.0
        };
        let dy = if self.anchor_offset_px.1.is_finite() {
            self.anchor_offset_px.1.clamp(-120.0, 120.0)
        } else {
            PLANT_DEFAULT_OFFSET_PX.1
        };
        (dx, dy)
    }

    fn safe_sway(&self) -> f32 {
        if self.sway_phase.is_finite() {
            self.sway_phase.rem_euclid(1.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn safe_pulse(&self) -> f32 {
        if self.watered_pulse.is_finite() {
            self.watered_pulse.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn snapshot(&self, suppressed: bool) -> PlantSnapshot {
        let stage = PlantStage::from_waterings(self.waterings);
        let active = self.active && !suppressed;
        PlantSnapshot {
            active,
            stage,
            waterings: self.waterings,
            sway_phase: if active { self.safe_sway() } else { 0.0 },
            anchor_offset_px: self.safe_offset(),
            watered_pulse: if active { self.safe_pulse() } else { 0.0 },
        }
    }
}

fn watering_line(prev: PlantStage, curr: PlantStage) -> &'static str {
    if curr != prev {
        match curr {
            PlantStage::Seedling => "小种子喝饱水啦~",
            PlantStage::Sprout => "哇！小花盆冒出嫩绿小芽啦~",
            PlantStage::Leafy => "小猫草舒展出绿油油的新叶子啦~",
            PlantStage::Budding => "快看，小花盆顶出圆鼓鼓的花苞啦~",
            PlantStage::Blooming => "叮！桌面小花朵终于绽放啦~",
        }
    } else {
        match curr {
            PlantStage::Blooming => "浇完水，小花朵晃晃脑袋更精神了~",
            _ => "咕嘟咕嘟，小绿芽又喝饱一口水~",
        }
    }
}

impl World {
    /// 当前小花盆是否处于桌面可见激活态（命中隐私/静默门控时返回 `false`）。
    pub fn plant_active(&self) -> bool {
        self.plant.is_active() && !self.plant_blocked()
    }

    /// 导出只读桌面小花盆状态快照（命中静默门控时 `active` 为 `false`，成长次数保留）。
    pub fn plant_snapshot(&self) -> PlantSnapshot {
        self.plant.snapshot(self.plant_blocked())
    }

    /// 查询最近一次复位写入的小花盆物理锚点。
    pub fn plant_anchor(&self) -> Option<Point> {
        self.plant.anchor()
    }

    /// 隐私与场景静默门控：隐私捂眼、`PasswordFocus`、`Fullscreen`、`Onboard`、`Depart`。
    pub(super) fn plant_blocked(&self) -> bool {
        self.perception.password_focus
            || self.cover.is_active()
            || self.perception.has_fullscreen()
            || self.onboard.is_some()
            || self.depart.is_some()
    }

    /// 将小花盆物理锚点归位到指定安全坐标（供 `reset_prop_anchors()` 联动）。
    pub(super) fn reset_plant_anchor_to(&mut self, anchor: Point) {
        self.plant.set_anchor(anchor);
        if self.plant_blocked() {
            self.plant.watered_pulse = 0.0;
        }
    }

    /// 处理 `Event::TogglePlant`：`Some(true)` 摆出、`Some(false)` 收起、`None` 切换。
    pub(super) fn handle_toggle_plant(&mut self, enable: Option<bool>) -> Vec<Effect> {
        let want_on = match enable {
            Some(flag) => flag,
            None => !self.plant.active,
        };
        if !want_on {
            if self.plant.active {
                self.plant.active = false;
                self.plant.watered_pulse = 0.0;
                return vec![Effect::Present];
            }
            return Vec::new();
        }
        if self.plant_blocked() {
            return Vec::new();
        }
        self.plant.active = true;
        vec![Effect::Present]
    }

    /// 处理 `Event::WaterPlant`：若未摆出则自动摆出，饱和累加浇水次数并激活短暂欢快脉动。
    pub(super) fn handle_water_plant(&mut self) -> Vec<Effect> {
        if self.plant_blocked() {
            return Vec::new();
        }
        let now = self.last_mono.unwrap_or(self.last_tick);
        let prev_stage = PlantStage::from_waterings(self.plant.waterings);
        self.plant.active = true;
        self.plant.waterings = self.plant.waterings.saturating_add(1);
        self.plant.watered_pulse = 1.0;
        let curr_stage = PlantStage::from_waterings(self.plant.waterings);
        self.affect.apply_impulse(AffectChannel::Joy, 0.14);

        let mut effects = Vec::with_capacity(3);
        if !self.perception.is_quiet() && !self.do_not_disturb && !self.pomodoro.is_quiet_focus() {
            if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.55, now) {
                effects.push(snd);
            }
            let text = watering_line(prev_stage, curr_stage).to_string();
            self.say_with_kind(
                text.clone(),
                crate::behavior::SpeechKind::Passive,
                now,
                PLANT_SPEAK_MS,
            );
            effects.push(Effect::Speak {
                text,
                ms: PLANT_SPEAK_MS,
                reason: Reason::Water,
            });
        }
        effects.push(Effect::Present);
        effects
    }

    /// 每拍推进小花盆微风摇曳相位与浇水脉动平滑衰减。
    pub(super) fn tick_plant(&mut self, dt_ms: u64) {
        if !self.plant.active || dt_ms == 0 {
            return;
        }
        if self.plant_blocked() {
            self.plant.watered_pulse = 0.0;
            return;
        }
        let step_sway = dt_ms as f32 / PLANT_SWAY_PERIOD_MS as f32;
        if step_sway.is_finite() {
            self.plant.sway_phase = (self.plant.sway_phase + step_sway).rem_euclid(1.0);
        }
        if self.plant.watered_pulse > 0.0 {
            let decay = dt_ms as f32 / PLANT_WATERED_PULSE_MS as f32;
            self.plant.watered_pulse = if decay.is_finite() {
                (self.plant.watered_pulse - decay).clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }
}

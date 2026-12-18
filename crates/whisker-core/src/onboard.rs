//! 首次开箱五幕状态机：纯内核逻辑，无 OS 依赖，按单调时钟确定性推进。
//! 规格见 `docs/ONBOARDING.md`。
//! 子模块导航：公开类型 `types`、落点布局 `layout`、包裹开箱 `package`、惊逃追逐 `flee`、铭牌输入 `nameplate`、外部输入 `input`、时钟步进 `tick`、各幕姿态 `pose`。

use crate::{
    geom::{Point, Rect},
    pose::{BodyMode, Collar, Emotion, Pose, Prop},
    sound::SoundCue,
    stats::{Breed, format_age, sanitize_age},
    time::MonoMs,
};

mod flee;
mod input;
mod layout;
mod nameplate;
mod package;
mod pose;
mod tick;
mod types;
use flee::{FLEE_FREEZE_MS, FleeCtx, FleeState};
pub use layout::{box_home, farthest_corner, nearest_corner};
use nameplate::NameplateState;
use package::{PackagePhase, PackageState};
pub use types::*;

/// 第二幕安抚时长，毫秒。
const CALM_LAND_MS: u64 = 250;
const CALM_LOOK_MS: u64 = 1500;

/// 第三、四幕三分钟无操作自动跳过，毫秒。
pub const IDLE_SKIP_MS: u64 = 180_000;
/// 确认/跳过后的短暂停留，让用户看清猫的话，毫秒。
const BEAT_SHORT_MS: u64 = 1600;
const BEAT_PASSED_MS: u64 = 2000;

/// 第五幕落户时长，毫秒。
const SETTLE_WALK_MS: u64 = 1500;
const SETTLE_PEEK_MS: u64 = 4000;
const SETTLE_STRETCH_MS: u64 = 5200;

/// 按箱面便签的两行约定格式化品种与归一化月龄。
pub fn format_shipping_note(breed: Breed, age_months: f32) -> String {
    format!(
        "{}\n{}",
        breed.short_label(),
        format_age(sanitize_age(age_months))
    )
}

/// 开箱状态机。
#[derive(Debug, Clone)]
pub struct OnboardState {
    act: OnboardAct,
    /// 是否重播模式：重播不覆盖 `persona.toml`、`llm.toml` 与 `onboard.json`。
    replay: bool,
    /// 锁屏、断连、休眠时暂停所有计时。
    paused: bool,
    /// 当前幕已经过的有效毫秒数（不含暂停时间）。
    act_ms: u64,
    /// 第一幕快递包裹与窜出子状态。
    package: PackageState,
    /// 第二幕惊逃与追逐子状态。
    flee: FleeState,
    /// 第三、四幕距离上次交互的空闲毫秒数，满 3 分钟自动跳过。
    idle_ms: u64,
    /// 上一次推进的单调时刻。
    last_mono: Option<MonoMs>,
    /// 主屏纸箱落点（主屏底居中）。
    box_pos: Point,
    /// 逃跑落脚角（确认后成为永久窝）。
    nest: Point,
    /// 当前幕起步时的窗口位置（用于插值移动）。
    move_start: Point,
    /// 当前窗口位置。
    cur_pos: Point,
    /// 朝向：true 为朝左。
    facing_left: bool,
    /// 猫星寄出便签文字（品种与年龄）。
    shipping_note: String,
    /// 猫当前名字（未确认前为草稿或默认“团子”）。
    name: String,
    /// 第三幕铭牌输入与动画子状态（草稿、聚焦、刻字/退格动画、530ms 光标闪动）。
    nameplate: NameplateState,
    /// 第三、四幕确认/跳过后的短暂停留计时。
    outro_ms: Option<u64>,
    /// 第四幕是否正在后台探活。
    call_busy: bool,
    /// 第四幕是否收到 402/429 等待用户点「先留着」。
    call_ask_keep: bool,
    /// 第四幕是否成功或先留着配置了大模型。
    has_llm: bool,
    /// 第四幕电波信号强度（0.0 断续灰，1.0 金色接通）。
    signal: f32,
    /// 当前气泡文字。
    speech: Option<String>,
    /// 进度标记。
    calmed: bool,
    named: bool,
    called: bool,
}

impl OnboardState {
    pub fn new(
        start_act: OnboardAct,
        replay: bool,
        initial_name: String,
        shipping_note: String,
        area: Rect,
        size: Point,
        now: MonoMs,
    ) -> (Self, Point) {
        let box_pos = box_home(area, size);
        let default_nest = farthest_corner(area, size, None);
        let name = if initial_name.trim().is_empty() {
            "团子".to_string()
        } else {
            initial_name.trim().to_string()
        };
        let shipping_note = shipping_note.trim().to_string();
        let mut st = Self {
            act: start_act,
            replay,
            paused: false,
            act_ms: 0,
            package: PackageState::default(),
            flee: FleeState::default(),
            idle_ms: 0,
            last_mono: Some(now),
            box_pos,
            nest: default_nest,
            move_start: box_pos,
            cur_pos: box_pos,
            facing_left: false,
            shipping_note,
            name,
            nameplate: NameplateState::default(),
            outro_ms: None,
            call_busy: false,
            call_ask_keep: false,
            has_llm: false,
            signal: 0.0,
            speech: None,
            calmed: matches!(
                start_act,
                OnboardAct::Nameplate | OnboardAct::Call | OnboardAct::Settle
            ),
            named: matches!(start_act, OnboardAct::Call | OnboardAct::Settle),
            called: matches!(start_act, OnboardAct::Settle),
        };
        st.enter_act(start_act, None, area, size, None);
        let pos = st.cur_pos;
        (st, pos)
    }

    pub fn act(&self) -> OnboardAct {
        self.act
    }

    pub fn is_replay(&self) -> bool {
        self.replay
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn nest(&self) -> Point {
        self.nest
    }

    #[cfg(test)]
    pub fn cur_pos(&self) -> Point {
        self.cur_pos
    }

    pub fn speech(&self) -> Option<&str> {
        self.speech.as_deref()
    }

    pub fn shipping_note(&self) -> &str {
        &self.shipping_note
    }

    pub fn set_paused(&mut self, paused: bool, now: MonoMs) {
        self.paused = paused;
        self.last_mono = Some(now);
    }

    /// 布局或屏幕工作区变化时重算箱子与角落基准。
    pub fn on_layout(&mut self, area: Rect, size: Point) {
        self.box_pos = box_home(area, size);
        self.nest = Point::new(
            self.nest
                .x
                .clamp(area.x, area.right().saturating_sub(size.x).max(area.x)),
            area.bottom().saturating_sub(size.y).max(area.y),
        );
    }

    /// 用户点击盒子或猫身上：第一幕落地等待时立刻弹盖窜出；第二幕僵住结束后立刻安抚。
    pub fn on_cat_click(&mut self, area: Rect, size: Point) -> OnboardStep {
        let mut step = OnboardStep::default();
        match self.act {
            OnboardAct::Package => {
                if self.package.on_click() {
                    step.sound = Some((SoundCue::BoxRustle, 0.85));
                }
            }
            OnboardAct::Flee if self.act_ms >= FLEE_FREEZE_MS => {
                self.enter_act(OnboardAct::Calm, None, area, size, Some(&mut step));
            }
            _ => {}
        }
        step
    }

    fn enter_act(
        &mut self,
        act: OnboardAct,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
        mut step: Option<&mut OnboardStep>,
    ) {
        let prev = self.act;
        self.act = act;
        self.act_ms = 0;
        self.idle_ms = 0;
        self.outro_ms = None;
        self.move_start = self.cur_pos;
        if let Some(s) = step.as_deref_mut() {
            s.entered_act = Some(act);
        }
        match act {
            OnboardAct::Package => {
                self.package.reset();
                self.cur_pos = self.box_pos;
                self.move_start = self.box_pos;
                self.speech = None;
            }
            OnboardAct::Flee => {
                self.flee.reset(cursor);
                self.nest = farthest_corner(area, size, cursor);
                self.facing_left = self.nest.x < self.cur_pos.x;
                self.speech = None;
            }
            OnboardAct::Calm => {
                if prev == OnboardAct::Flee {
                    self.nest = if self.flee.had_cursor() {
                        nearest_corner(area, size, self.cur_pos)
                    } else {
                        farthest_corner(area, size, None)
                    };
                }
                if let Some(s) = step {
                    s.sound = Some((SoundCue::Purr, 0.65));
                }
                self.speech = Some("……你不抓我吗？".to_string());
            }
            OnboardAct::Nameplate => {
                let clamped =
                    layout::clamp_pos(area, size, Point::new(self.cur_pos.x, self.box_pos.y));
                if clamped != self.cur_pos {
                    self.cur_pos = clamped;
                    if let Some(s) = step {
                        s.move_to = Some(clamped);
                    }
                }
                self.move_start = self.cur_pos;
                self.nameplate.reset();
                self.speech = Some("点铭牌开始刻".to_string());
            }
            OnboardAct::Call => {
                self.call_busy = false;
                self.call_ask_keep = false;
                self.signal = 0.0;
                self.speech = Some("喵星……听不见……".to_string());
            }
            OnboardAct::Settle => {
                self.facing_left = self.nest.x < self.cur_pos.x;
                self.speech = None;
            }
        }
    }
}

#[cfg(test)]
mod tests;

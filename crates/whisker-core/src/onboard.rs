//! 首次开箱五幕状态机：纯内核逻辑，无 OS 依赖，按单调时钟确定性推进。
//! 规格见 `docs/ONBOARDING.md`。
//! 子模块导航：公开类型 `types`、落点布局 `layout`、包裹开箱 `package`、惊逃追逐 `flee`、铭牌输入 `nameplate`、各幕姿态 `pose`。

use crate::{
    geom::{Point, Rect},
    pose::{BodyMode, Collar, Emotion, Pose, Prop},
    sound::SoundCue,
    time::MonoMs,
};

mod flee;
mod layout;
mod nameplate;
mod package;
mod pose;
mod types;
use flee::{FLEE_FREEZE_MS, FleeCtx, FleeState};
pub use layout::{box_home, farthest_corner, nearest_corner};
use nameplate::NameplateState;
use package::{PackagePhase, PackageState};
pub use types::*;

/// 第二幕安抚时长，毫秒。
const CALM_LAND_MS: u64 = 250;
const CALM_LOOK_MS: u64 = 1500;
const CALM_WALK_MS: u64 = 3000;

/// 第三、四幕三分钟无操作自动跳过，毫秒。
pub const IDLE_SKIP_MS: u64 = 180_000;
/// 确认/跳过后的短暂停留，让用户看清猫的话，毫秒。
const BEAT_SHORT_MS: u64 = 1600;
const BEAT_PASSED_MS: u64 = 2000;

/// 第五幕落户时长，毫秒。
const SETTLE_WALK_MS: u64 = 1500;
const SETTLE_PEEK_MS: u64 = 4000;
const SETTLE_STRETCH_MS: u64 = 5200;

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

    /// 处理外部输入（铭牌敲字、呼叫、跳过、跳转）。
    pub fn handle_input(
        &mut self,
        input: OnboardInput,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
    ) -> OnboardStep {
        let mut step = OnboardStep::default();
        match input {
            OnboardInput::JumpAct(target) => {
                self.enter_act(target, cursor, area, size, Some(&mut step));
                step.move_to = Some(self.cur_pos);
            }
            OnboardInput::FocusNameplate => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.nameplate.focus();
                    self.idle_ms = 0;
                    if self.speech.as_deref() == Some("点铭牌开始刻") {
                        self.speech = None;
                    }
                }
            }
            OnboardInput::NameComposeTick => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.idle_ms = 0;
                    step.sound = Some(self.nameplate.compose_tick());
                }
            }
            OnboardInput::SetNameText { text, error_line } => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.idle_ms = 0;
                    step.sound = self.nameplate.set_text(text, error_line.is_some());
                    if let Some(line) = error_line {
                        self.speech = Some(line);
                    } else if self.speech.as_deref() == Some("点铭牌开始刻")
                        || self.speech.as_deref() == Some("铭牌刻不下了")
                        || self.speech.as_deref() == Some("这个字刻不出来")
                    {
                        self.speech = None;
                    }
                }
            }
            OnboardInput::ConfirmName { name } => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    let clean = name.trim();
                    if !clean.is_empty() {
                        self.name = clean.to_string();
                        self.nameplate.confirm(clean);
                        self.named = true;
                        self.speech = Some(format!("{}……是我吗？", self.name));
                        self.outro_ms = Some(0);
                        step.sound = Some((SoundCue::Chime, 0.80));
                        if !self.replay {
                            step.save_name = Some(self.name.clone());
                            step.progress = Some(self.progress_flags(false));
                        }
                    }
                }
            }
            OnboardInput::SkipName => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.finish_name_skip(&mut step);
                }
            }
            OnboardInput::CallStart => {
                if self.act == OnboardAct::Call && !self.call_busy && self.outro_ms.is_none() {
                    self.call_busy = true;
                    self.call_ask_keep = false;
                    self.idle_ms = 0;
                    self.speech = Some("呼叫喵星中……".to_string());
                }
            }
            OnboardInput::CallValidationError { line } => {
                if self.act == OnboardAct::Call && !self.call_busy && self.outro_ms.is_none() {
                    self.call_ask_keep = false;
                    self.idle_ms = 0;
                    self.speech = Some(line);
                }
            }
            OnboardInput::CallPingResult {
                passed,
                ask_keep,
                line,
            } => {
                if self.act == OnboardAct::Call && self.call_busy && self.outro_ms.is_none() {
                    self.call_busy = false;
                    self.idle_ms = 0;
                    self.speech = Some(line);
                    if passed {
                        self.signal = 1.0;
                        self.has_llm = true;
                        self.called = true;
                        self.call_ask_keep = false;
                        self.outro_ms = Some(0);
                        step.sound = Some((SoundCue::Chime, 0.85));
                        if !self.replay {
                            step.save_llm = true;
                            step.progress = Some(self.progress_flags(false));
                        }
                    } else {
                        self.signal = 0.0;
                        self.call_ask_keep = ask_keep;
                    }
                }
            }
            OnboardInput::CallKeep => {
                if self.act == OnboardAct::Call && self.call_ask_keep && self.outro_ms.is_none() {
                    self.call_ask_keep = false;
                    self.has_llm = true;
                    self.called = true;
                    self.speech = Some("等充上话费再叫你".to_string());
                    self.outro_ms = Some(0);
                    if !self.replay {
                        step.save_llm = true;
                        step.progress = Some(self.progress_flags(false));
                    }
                }
            }
            OnboardInput::CallSkip => {
                if self.act == OnboardAct::Call && self.outro_ms.is_none() {
                    self.finish_call_skip(&mut step);
                }
            }
        }
        step
    }

    /// 推进一拍单调时钟。
    pub fn tick(
        &mut self,
        now: MonoMs,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
        scale: f32,
    ) -> OnboardStep {
        let dt = self
            .last_mono
            .map(|last| now.0.saturating_sub(last.0))
            .unwrap_or(0)
            .min(500);
        self.last_mono = Some(now);
        if self.paused || dt == 0 {
            return OnboardStep::default();
        }
        self.act_ms = self.act_ms.saturating_add(dt);
        self.nameplate.tick(
            dt,
            self.act == OnboardAct::Nameplate && self.outro_ms.is_none(),
        );

        let mut step = OnboardStep::default();
        match self.act {
            OnboardAct::Package => {
                let pt = self
                    .package
                    .tick(dt, self.box_pos, cursor, area, size, scale);
                if let Some(left) = pt.facing_left {
                    self.facing_left = left;
                }
                if let Some(pos) = pt.pos {
                    self.cur_pos = pos;
                    step.move_to = Some(pos);
                }
                if pt.sound.is_some() {
                    step.sound = pt.sound;
                }
                if pt.enter_flee {
                    self.enter_act(OnboardAct::Flee, cursor, area, size, Some(&mut step));
                }
            }
            OnboardAct::Flee => {
                let ctx = FleeCtx {
                    cur_pos: self.cur_pos,
                    cursor,
                    area,
                    size,
                    scale,
                };
                let ft = self.flee.tick(self.act_ms, dt, ctx);
                if let Some(left) = ft.facing_left {
                    self.facing_left = left;
                }
                if let Some(pos) = ft.pos {
                    self.cur_pos = pos;
                    step.move_to = Some(pos);
                }
                if let Some(line) = ft.speech {
                    self.speech = Some(line.to_string());
                }
                if ft.sound.is_some() {
                    step.sound = ft.sound;
                }
                if ft.calm {
                    self.enter_act(OnboardAct::Calm, cursor, area, size, Some(&mut step));
                }
            }
            OnboardAct::Calm => {
                if self.act_ms < CALM_LOOK_MS {
                    if self.move_start.y < self.box_pos.y {
                        let u = (self.act_ms as f32 / CALM_LAND_MS as f32).clamp(0.0, 1.0);
                        let ny = f64::from(self.move_start.y)
                            + f64::from(self.box_pos.y - self.move_start.y) * f64::from(u * u);
                        let next = Point::new(self.move_start.x, ny.round() as i32);
                        if next != self.cur_pos {
                            self.cur_pos = next;
                            step.move_to = Some(next);
                        }
                        if u >= 1.0 {
                            self.move_start.y = self.box_pos.y;
                        }
                    }
                    if let Some(c) = cursor {
                        self.facing_left = c.x < self.cur_pos.x + size.x / 2;
                    }
                } else if self.act_ms < CALM_WALK_MS {
                    self.move_start.y = self.box_pos.y;
                    self.facing_left = self.box_pos.x < self.move_start.x;
                    let t =
                        (self.act_ms - CALM_LOOK_MS) as f32 / (CALM_WALK_MS - CALM_LOOK_MS) as f32;
                    self.move_lerp(self.box_pos, t, &mut step);
                } else {
                    if self.cur_pos != self.box_pos {
                        self.cur_pos = self.box_pos;
                        step.move_to = Some(self.box_pos);
                    }
                    self.calmed = true;
                    if !self.replay {
                        step.progress = Some(self.progress_flags(false));
                    }
                    self.enter_act(OnboardAct::Nameplate, cursor, area, size, Some(&mut step));
                }
            }
            OnboardAct::Nameplate => {
                if let Some(outro) = self.outro_ms {
                    let next = outro.saturating_add(dt);
                    self.outro_ms = Some(next);
                    if next >= BEAT_SHORT_MS {
                        self.enter_act(OnboardAct::Call, cursor, area, size, Some(&mut step));
                    }
                } else {
                    self.idle_ms = self.idle_ms.saturating_add(dt);
                    if self.idle_ms >= IDLE_SKIP_MS {
                        self.finish_name_skip(&mut step);
                    }
                }
            }
            OnboardAct::Call => {
                if let Some(outro) = self.outro_ms {
                    let next = outro.saturating_add(dt);
                    self.outro_ms = Some(next);
                    let wait = if self.signal >= 0.5 {
                        BEAT_PASSED_MS
                    } else {
                        BEAT_SHORT_MS
                    };
                    if next >= wait {
                        self.enter_act(OnboardAct::Settle, cursor, area, size, Some(&mut step));
                    }
                } else if !self.call_busy {
                    self.idle_ms = self.idle_ms.saturating_add(dt);
                    if self.idle_ms >= IDLE_SKIP_MS {
                        self.finish_call_skip(&mut step);
                    }
                }
            }
            OnboardAct::Settle => {
                if self.act_ms < SETTLE_WALK_MS {
                    let t = self.act_ms as f32 / SETTLE_WALK_MS as f32;
                    self.move_lerp(self.nest, t, &mut step);
                } else if self.act_ms < SETTLE_PEEK_MS {
                    if self.cur_pos != self.nest {
                        self.cur_pos = self.nest;
                        step.move_to = Some(self.nest);
                    }
                    if self.speech.is_none() {
                        let line = if self.has_llm {
                            format!("{}，今天开始就住在这里啦。", self.name)
                        } else {
                            format!("{}，先这样住下啦。", self.name)
                        };
                        self.speech = Some(line);
                    }
                } else if self.act_ms < SETTLE_STRETCH_MS {
                    // 伸懒腰
                } else {
                    if !self.replay {
                        step.progress = Some(self.progress_flags(true));
                    }
                    step.sound = Some((SoundCue::Chime, 0.80));
                    step.finished = true;
                }
            }
        }
        step
    }

    fn move_lerp(&mut self, target: Point, t: f32, step: &mut OnboardStep) {
        let t = f64::from(t.clamp(0.0, 1.0));
        let nx =
            f64::from(self.move_start.x) + (f64::from(target.x) - f64::from(self.move_start.x)) * t;
        let ny =
            f64::from(self.move_start.y) + (f64::from(target.y) - f64::from(self.move_start.y)) * t;
        let next = Point::new(nx.round() as i32, ny.round() as i32);
        if next != self.cur_pos {
            self.cur_pos = next;
            step.move_to = Some(next);
        }
    }

    fn finish_name_skip(&mut self, step: &mut OnboardStep) {
        self.name = "团子".to_string();
        self.named = true;
        self.speech = Some("那……先叫我团子吧。".to_string());
        self.outro_ms = Some(0);
        if !self.replay {
            step.progress = Some(self.progress_flags(false));
        }
    }

    fn finish_call_skip(&mut self, step: &mut OnboardStep) {
        self.call_busy = false;
        self.call_ask_keep = false;
        self.called = true;
        self.speech = Some("那……以后再打吧。".to_string());
        self.outro_ms = Some(0);
        if !self.replay {
            step.progress = Some(self.progress_flags(false));
        }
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
                self.cur_pos = self.box_pos;
                self.move_start = self.box_pos;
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

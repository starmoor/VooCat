//! 首次开箱五幕状态机：纯内核逻辑，无 OS 依赖，按单调时钟确定性推进。
//! 规格见 `docs/ONBOARDING.md`。

use crate::{
    geom::{Point, Rect},
    pose::{BodyMode, Collar, Emotion, Pose},
    time::MonoMs,
};

/// 第一幕纸箱各阶段时长，毫秒。
const PKG_DROP_MS: u64 = 600;
const PKG_LAND_MS: u64 = 900;
const PKG_PAUSE_MS: u64 = 1400;
const PKG_SHAKE_MS: u64 = 2200;
const PKG_OPEN_MS: u64 = 2700;

/// 第二幕逃跑与安抚时长，毫秒。
const FLEE_FREEZE_MS: u64 = 500;
const FLEE_DASH_MS: u64 = 1500;
const FLEE_AUTO_CALM_MS: u64 = 8000;
const CALM_LOOK_MS: u64 = 1500;
const CALM_WALK_MS: u64 = 3000;
/// 安抚触发距离，逻辑像素。
const CALM_DISTANCE_LOGICAL: f32 = 300.0;

/// 第三、四幕三分钟无操作自动跳过，毫秒。
pub const IDLE_SKIP_MS: u64 = 180_000;
/// 确认/跳过后的短暂停留，让用户看清猫的话，毫秒。
const BEAT_SHORT_MS: u64 = 1600;
const BEAT_PASSED_MS: u64 = 2000;

/// 第五幕落户时长，毫秒。
const SETTLE_DRAG_MS: u64 = 1500;
const SETTLE_PEEK_MS: u64 = 4000;
const SETTLE_STRETCH_MS: u64 = 5200;

/// 铭牌刻字动画时长，毫秒。
const ENGRAVE_ANIM_MS: u64 = 250;

/// 开箱的五幕（第二幕拆成逃跑和安抚两段，便于状态查询与跳转测试）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardAct {
    /// 第一幕：快递包裹落地、晃动、开盖。
    Package,
    /// 第二幕前半：定住、逃到最远角落、发抖。
    Flee,
    /// 第二幕后半：被安抚、走回箱边嗅探。
    Calm,
    /// 第三幕：鱼形铭牌取名。
    Nameplate,
    /// 第四幕：纸杯土电话呼叫喵星。
    Call,
    /// 第五幕：拖空箱回窝、落户。
    Settle,
}

impl OnboardAct {
    pub const fn as_str(self) -> &'static str {
        match self {
            OnboardAct::Package => "package",
            OnboardAct::Flee => "flee",
            OnboardAct::Calm => "calm",
            OnboardAct::Nameplate => "nameplate",
            OnboardAct::Call => "call",
            OnboardAct::Settle => "settle",
        }
    }

    pub fn parse(raw: &str) -> Option<OnboardAct> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "package" | "1" => Some(OnboardAct::Package),
            "flee" | "2" => Some(OnboardAct::Flee),
            "calm" => Some(OnboardAct::Calm),
            "nameplate" | "name" | "3" => Some(OnboardAct::Nameplate),
            "call" | "llm" | "4" => Some(OnboardAct::Call),
            "settle" | "5" => Some(OnboardAct::Settle),
            _ => None,
        }
    }
}

/// 外部输入到开箱状态机的动作（来自 Win32 输入框、点击或 `sim-*` 控制命令）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnboardInput {
    /// 点击或聚焦铭牌输入框，亮起铭牌。
    FocusNameplate,
    /// 第三幕铭牌文本变化。若校验不通过，调用方传入猫要说的提示语。
    SetNameText {
        text: String,
        error_line: Option<String>,
    },
    /// 第三幕确认有效名字。
    ConfirmName { name: String },
    /// 第三幕点「先不取名」。
    SkipName,
    /// 第四幕点「呼叫」并通过本地校验，开始后台探活。
    CallStart,
    /// 第四幕本地校验失败（空 key、坏地址、缺模型等），猫说提示语。
    CallValidationError { line: String },
    /// 第四幕后台探活返回结果。
    CallPingResult {
        passed: bool,
        ask_keep: bool,
        line: String,
    },
    /// 第四幕 402/429 后用户点「先留着」。
    CallKeep,
    /// 第四幕点「以后再说」。
    CallSkip,
    /// 测试控制：直接跳到指定幕。
    JumpAct(OnboardAct),
}

/// 渲染层画开箱道具需要的全部参数。
#[derive(Debug, Clone, PartialEq)]
pub struct OnboardVisual {
    pub show_cat: bool,
    pub package: Option<PackageVisual>,
    pub tag: Option<TagVisual>,
    pub call: Option<CallVisual>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackageVisual {
    pub lift: f32,
    pub squash: f32,
    pub tilt: f32,
    pub open: f32,
    pub dust: f32,
    pub offset_x: f32,
    pub show_label: bool,
    pub in_front_of_cat: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TagVisual {
    pub name: String,
    pub engrave: f32,
    pub tilt: f32,
    pub dimmed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CallVisual {
    pub phase: f32,
    pub signal: f32,
    pub calling: bool,
}

/// 平台层同步开箱交互窗需要的只读快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardUiSnapshot {
    pub act: OnboardAct,
    pub name_text: String,
    pub name_focused: bool,
    pub call_busy: bool,
    pub call_ask_keep: bool,
    pub hint: String,
}

/// 一次开箱推进产生的外部动作。
#[derive(Debug, Default)]
pub struct OnboardStep {
    pub move_to: Option<Point>,
    pub progress: Option<OnboardProgressFlags>,
    pub save_name: Option<String>,
    pub save_llm: bool,
    pub finished: bool,
}

/// 写回 `onboard.json` 的四个布尔进度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardProgressFlags {
    pub calmed: bool,
    pub named: bool,
    pub called: bool,
    pub done: bool,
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
    /// 第二幕发抖累计毫秒数，满 8 秒自动安抚。
    shiver_ms: u64,
    /// 第三、四幕距离上次交互的空闲毫秒数，满 3 分钟自动跳过。
    idle_ms: u64,
    /// 上一次推进的单调时刻。
    last_mono: Option<MonoMs>,
    /// 主屏纸箱落点（主屏底居中）。
    box_pos: Point,
    /// 逃跑目标角（确认后成为永久窝）。
    nest: Point,
    /// 当前幕起步时的窗口位置（用于插值移动）。
    move_start: Point,
    /// 当前窗口位置。
    cur_pos: Point,
    /// 朝向：true 为朝左。
    facing_left: bool,
    /// 猫当前名字（未确认前为草稿或默认“团子”）。
    name: String,
    /// 第三幕输入框当前文字。
    name_draft: String,
    /// 第三幕是否已激活输入。
    name_focused: bool,
    /// 第三幕最近一次敲字后的刻字动画进度（0..ENGRAVE_ANIM_MS）。
    engrave_ms: u64,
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
        area: Rect,
        size: Point,
        now: MonoMs,
    ) -> (Self, Point) {
        let box_pos = box_home(area, size);
        let default_nest = Point::new(
            (area.right() - size.x).max(area.x),
            (area.bottom() - size.y).max(area.y),
        );
        let name = if initial_name.trim().is_empty() {
            "团子".to_string()
        } else {
            initial_name.trim().to_string()
        };
        let mut st = Self {
            act: start_act,
            replay,
            paused: false,
            act_ms: 0,
            shiver_ms: 0,
            idle_ms: 0,
            last_mono: Some(now),
            box_pos,
            nest: default_nest,
            move_start: box_pos,
            cur_pos: box_pos,
            facing_left: false,
            name,
            name_draft: String::new(),
            name_focused: false,
            engrave_ms: ENGRAVE_ANIM_MS,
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
        st.enter_act(start_act, None, area, size);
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
                .clamp(area.x, (area.right() - size.x).max(area.x)),
            (area.bottom() - size.y).max(area.y),
        );
    }

    /// 供平台层同步原生输入窗。
    pub fn ui_snapshot(&self) -> OnboardUiSnapshot {
        let hint = match self.act {
            OnboardAct::Nameplate => {
                if self.name_focused {
                    self.speech.clone().unwrap_or_default()
                } else {
                    "点铭牌开始刻".to_string()
                }
            }
            OnboardAct::Call => self.speech.clone().unwrap_or_default(),
            _ => String::new(),
        };
        OnboardUiSnapshot {
            act: self.act,
            name_text: self.name_draft.clone(),
            name_focused: self.name_focused,
            call_busy: self.call_busy,
            call_ask_keep: self.call_ask_keep,
            hint,
        }
    }

    /// 用户在第二幕点了猫身上：立刻安抚。
    pub fn on_cat_click(&mut self, area: Rect, size: Point) -> OnboardStep {
        if self.act == OnboardAct::Flee && self.act_ms >= FLEE_DASH_MS {
            self.enter_act(OnboardAct::Calm, None, area, size);
        }
        OnboardStep::default()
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
                self.enter_act(target, cursor, area, size);
                step.move_to = Some(self.cur_pos);
            }
            OnboardInput::FocusNameplate => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.name_focused = true;
                    self.idle_ms = 0;
                    if self.speech.as_deref() == Some("点铭牌开始刻") {
                        self.speech = None;
                    }
                }
            }
            OnboardInput::SetNameText { text, error_line } => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.name_focused = true;
                    self.idle_ms = 0;
                    if error_line.is_none() && text != self.name_draft {
                        self.name_draft = text;
                        self.engrave_ms = 0;
                    }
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
                        self.name_draft = clean.to_string();
                        self.name_focused = true;
                        self.engrave_ms = 0;
                        self.named = true;
                        self.speech = Some(format!("{}……是我吗？", self.name));
                        self.outro_ms = Some(0);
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
        self.engrave_ms = self.engrave_ms.saturating_add(dt).min(ENGRAVE_ANIM_MS);

        let mut step = OnboardStep::default();
        match self.act {
            OnboardAct::Package => {
                if self.act_ms >= PKG_OPEN_MS {
                    self.enter_act(OnboardAct::Flee, cursor, area, size);
                }
            }
            OnboardAct::Flee => {
                if self.act_ms < FLEE_FREEZE_MS {
                    // 定住 0.5 秒
                } else if self.act_ms < FLEE_DASH_MS {
                    let t = (self.act_ms - FLEE_FREEZE_MS) as f32
                        / (FLEE_DASH_MS - FLEE_FREEZE_MS) as f32;
                    let ease = 1.0 - (1.0 - t).powi(2);
                    let nx =
                        self.move_start.x as f32 + (self.nest.x - self.move_start.x) as f32 * ease;
                    let ny =
                        self.move_start.y as f32 + (self.nest.y - self.move_start.y) as f32 * ease;
                    let next = Point::new(nx.round() as i32, ny.round() as i32);
                    if next != self.cur_pos {
                        self.cur_pos = next;
                        step.move_to = Some(next);
                    }
                } else {
                    if self.cur_pos != self.nest {
                        self.cur_pos = self.nest;
                        step.move_to = Some(self.nest);
                    }
                    if self.speech.is_none() {
                        self.speech = Some("别、别过来……".to_string());
                    }
                    self.shiver_ms = self.shiver_ms.saturating_add(dt);
                    let near = cursor.is_some_and(|c| {
                        let cx = self.cur_pos.x + size.x / 2;
                        let cy = self.cur_pos.y + size.y * 2 / 3;
                        let dx = (c.x - cx) as f32;
                        let dy = (c.y - cy) as f32;
                        (dx * dx + dy * dy).sqrt() <= CALM_DISTANCE_LOGICAL * scale.max(0.5)
                    });
                    if near || self.shiver_ms >= FLEE_AUTO_CALM_MS {
                        self.enter_act(OnboardAct::Calm, cursor, area, size);
                    }
                }
            }
            OnboardAct::Calm => {
                if self.act_ms < CALM_LOOK_MS {
                    if let Some(c) = cursor {
                        self.facing_left = c.x < self.cur_pos.x + size.x / 2;
                    }
                } else if self.act_ms < CALM_WALK_MS {
                    self.facing_left = self.box_pos.x < self.move_start.x;
                    let t =
                        (self.act_ms - CALM_LOOK_MS) as f32 / (CALM_WALK_MS - CALM_LOOK_MS) as f32;
                    let nx =
                        self.move_start.x as f32 + (self.box_pos.x - self.move_start.x) as f32 * t;
                    let ny =
                        self.move_start.y as f32 + (self.box_pos.y - self.move_start.y) as f32 * t;
                    let next = Point::new(nx.round() as i32, ny.round() as i32);
                    if next != self.cur_pos {
                        self.cur_pos = next;
                        step.move_to = Some(next);
                    }
                } else {
                    if self.cur_pos != self.box_pos {
                        self.cur_pos = self.box_pos;
                        step.move_to = Some(self.box_pos);
                    }
                    self.calmed = true;
                    if !self.replay {
                        step.progress = Some(self.progress_flags(false));
                    }
                    self.enter_act(OnboardAct::Nameplate, cursor, area, size);
                }
            }
            OnboardAct::Nameplate => {
                if let Some(outro) = self.outro_ms {
                    let next = outro.saturating_add(dt);
                    self.outro_ms = Some(next);
                    if next >= BEAT_SHORT_MS {
                        self.enter_act(OnboardAct::Call, cursor, area, size);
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
                        self.enter_act(OnboardAct::Settle, cursor, area, size);
                    }
                } else if !self.call_busy {
                    self.idle_ms = self.idle_ms.saturating_add(dt);
                    if self.idle_ms >= IDLE_SKIP_MS {
                        self.finish_call_skip(&mut step);
                    }
                }
            }
            OnboardAct::Settle => {
                if self.act_ms < SETTLE_DRAG_MS {
                    let t = self.act_ms as f32 / SETTLE_DRAG_MS as f32;
                    let nx =
                        self.move_start.x as f32 + (self.nest.x - self.move_start.x) as f32 * t;
                    let ny =
                        self.move_start.y as f32 + (self.nest.y - self.move_start.y) as f32 * t;
                    let next = Point::new(nx.round() as i32, ny.round() as i32);
                    if next != self.cur_pos {
                        self.cur_pos = next;
                        step.move_to = Some(next);
                    }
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
                    step.finished = true;
                }
            }
        }
        step
    }

    /// 这一刻猫的姿态。
    pub fn pose(&self, base: &Pose) -> Pose {
        let mut p = *base;
        p.flip = self.facing_left;
        p.collar = if self.named {
            Collar::FishTag
        } else {
            Collar::None
        };
        let sec = self.act_ms as f32 / 1000.0;
        match self.act {
            OnboardAct::Package => {
                // 开盖瞬间从箱子里惊恐炸毛蹦出来！
                let pop = if self.act_ms >= PKG_SHAKE_MS {
                    ((self.act_ms - PKG_SHAKE_MS) as f32 / (PKG_OPEN_MS - PKG_SHAKE_MS) as f32)
                        .clamp(0.0, 1.0)
                } else {
                    0.0
                };
                p.mode = BodyMode::Stand;
                p.emotion = Emotion::Panic;
                p.fur_puff = 1.0;
                p.spine_arch = 0.72 * pop;
                p.body_squash = 0.85 + 0.35 * (pop * std::f32::consts::PI).sin();
                p.body_dy = 14.0 * (1.0 - pop) - 22.0 * (pop * std::f32::consts::PI).sin();
                p.ear_l = -26.0;
                p.ear_r = -26.0;
                p.eye_open = 1.0;
                p.pupil_scale = 0.32;
                p.paw_spread = 1.0;
                p.tail_lift = 30.0;
                p.ground_alpha = if self.act_ms >= PKG_DROP_MS {
                    0.85
                } else {
                    0.0
                };
            }
            OnboardAct::Flee => {
                p.emotion = Emotion::Panic;
                if self.act_ms < FLEE_FREEZE_MS {
                    // 落地瞬间惊恐炸毛弓背定住（汤姆猫式触电弹跳）
                    let u = self.act_ms as f32 / FLEE_FREEZE_MS as f32;
                    let hop = (u * std::f32::consts::PI).sin();
                    p.mode = BodyMode::Stand;
                    p.fur_puff = 1.0;
                    p.spine_arch = 0.85;
                    p.body_dy = -16.0 * hop;
                    p.body_squash = 1.08 - 0.14 * u;
                    p.ear_l = -26.0;
                    p.ear_r = -26.0;
                    p.eye_open = 1.0;
                    p.pupil_scale = 0.30;
                    p.paw_spread = 1.0;
                    p.tail_lift = 32.0;
                    p.ground_alpha = 0.75;
                } else if self.act_ms < FLEE_DASH_MS {
                    // Tom & Jerry 炸毛狂奔：高频风火轮拨腿、弓背炸毛、瓶刷尾、后方扬尘与速度线
                    p.mode = BodyMode::Stand;
                    let stride = (sec * 34.0).sin();
                    p.leg_dx = [stride * 12.0, -stride * 12.0, -stride * 11.5, stride * 11.5];
                    p.leg_lift = [
                        stride.max(0.0) * 9.0,
                        (-stride).max(0.0) * 9.0,
                        (-stride).max(0.0) * 8.0,
                        stride.max(0.0) * 8.0,
                    ];
                    p.fur_puff = 1.0;
                    p.panic_run = 1.0;
                    p.spine_arch = 0.65;
                    p.body_tilt = 14.0;
                    p.body_dy = -5.5 - (sec * 34.0).cos().abs() * 3.0;
                    p.body_squash = 1.12;
                    p.ear_l = -28.0;
                    p.ear_r = -24.0;
                    p.eye_open = 1.0;
                    p.pupil_scale = 0.32;
                    p.paw_spread = 1.0;
                    p.tail_lift = 24.0;
                    p.tail_wag = (sec * 24.0).sin() * 20.0;
                    p.ground_alpha = 0.70;
                    p.landing_dust = 0.55;
                } else {
                    // 逃到角落缩着发抖，毛还炸着
                    p.mode = BodyMode::Sit;
                    p.body_dx = (sec * 46.0).sin() * 2.5;
                    p.body_squash = 0.9;
                    p.fur_puff = 0.85;
                    p.ear_l = -22.0;
                    p.ear_r = -22.0;
                    p.eye_open = 1.0;
                    p.pupil_scale = 0.38;
                    p.tail_lift = -10.0;
                }
            }
            OnboardAct::Calm => {
                p.emotion = Emotion::Curious;
                if self.act_ms < CALM_LOOK_MS {
                    p.mode = BodyMode::Sit;
                    p.fur_puff = 0.25;
                    p.ear_l = 4.0;
                    p.ear_r = 4.0;
                    p.head_tilt = 7.0;
                    p.pupil_scale = 1.15;
                } else {
                    p.mode = BodyMode::Stand;
                    let stride = (sec * 10.0).sin();
                    p.leg_dx = [stride * 5.0, -stride * 5.0, -stride * 5.0, stride * 5.0];
                    p.leg_lift = [
                        stride.max(0.0) * 3.5,
                        (-stride).max(0.0) * 3.5,
                        (-stride).max(0.0) * 3.0,
                        stride.max(0.0) * 3.0,
                    ];
                    p.head_dy = 4.0;
                }
            }
            OnboardAct::Nameplate => {
                p.mode = BodyMode::Sit;
                p.gaze_x = 0.0;
                p.gaze_y = -0.75;
                let twitch = if self.engrave_ms < ENGRAVE_ANIM_MS {
                    let t = self.engrave_ms as f32 / ENGRAVE_ANIM_MS as f32;
                    (t * std::f32::consts::PI).sin() * 8.0
                } else {
                    0.0
                };
                p.ear_l = 4.0 + twitch;
                p.ear_r = 4.0 - twitch * 0.5;
                if self.outro_ms.is_some() && self.named {
                    p.emotion = Emotion::Happy;
                    p.blush = 1.0;
                    p.head_tilt = 8.0;
                } else {
                    p.emotion = Emotion::Curious;
                }
            }
            OnboardAct::Call => {
                p.mode = BodyMode::Sit;
                p.eye_l = 1.0;
                p.eye_r = 1.0;
                if self.call_busy {
                    // 呼叫中：加快节奏连贯舔毛（约 0.95 秒一舔），闭眼专心接收信号
                    let (dip, hdx, hdy, tilt, tongue, lick_p, _leg_push, _) =
                        groom_lick_cycle(sec, 0.95, 0.28, false);
                    p.hind_antenna = 1.0;
                    p.paw_spread = 1.0;
                    p.head_dip = dip;
                    p.head_dx = hdx;
                    p.head_dy = hdy;
                    p.head_tilt = tilt;
                    p.tongue_out = tongue;
                    p.lick_phase = lick_p;
                    p.eye_open = 0.0;
                    p.gaze_x = -0.92;
                    p.gaze_y = 0.92;
                    p.ear_l = -0.15 + (sec * 6.0).sin() * 0.12;
                    p.ear_r = -0.10 - (sec * 6.0).sin() * 0.12;
                    p.tail_lift = 0.05;
                    p.fur_puff = 0.35;
                } else if self.signal >= 0.5 {
                    p.emotion = Emotion::Happy;
                    p.hind_antenna = 0.0;
                    p.head_dip = 0.0;
                    p.tongue_out = 0.0;
                    p.eye_open = 1.0;
                    p.ear_l = 8.0;
                    p.ear_r = 8.0;
                    p.tail_lift = 16.0;
                    p.blush = 0.85;
                    p.pupil_scale = 1.25;
                } else if self.outro_ms.is_some() {
                    p.hind_antenna = 0.0;
                    p.head_dip = 0.0;
                    p.tongue_out = 0.0;
                    p.ear_l = -10.0;
                    p.ear_r = -10.0;
                } else {
                    // 等待连线：自然节奏的真实舔毛循环（每 3 下舔毛后短暂停顿再继续），
                    // 低头凑近 -> 伸舌向上顺毛舔 -> 收舌回位；眼神始终锁定舔毛部位不乱瞟。
                    let (dip, hdx, hdy, tilt, tongue, lick_p, leg_push, eye_open) =
                        groom_lick_cycle(sec, 1.45, 0.30, true);
                    p.hind_antenna = (0.95 + leg_push * 0.04).clamp(0.0, 1.0);
                    p.paw_spread = 0.85;
                    p.head_dip = dip;
                    p.head_dx = hdx;
                    p.head_dy = hdy;
                    p.head_tilt = tilt;
                    p.tongue_out = tongue;
                    p.lick_phase = lick_p;
                    p.eye_open = eye_open;
                    p.gaze_x = -0.92;
                    p.gaze_y = 0.92;
                    p.ear_l = -0.22 + (sec * 1.8).sin() * 0.08;
                    p.ear_r = -0.14 - (sec * 1.8).sin() * 0.08;
                    p.fur_puff = 0.35;
                }
            }
            OnboardAct::Settle => {
                p.emotion = Emotion::Happy;
                if self.act_ms < SETTLE_DRAG_MS {
                    p.mode = BodyMode::Stand;
                    let stride = (sec * 9.0).sin();
                    p.leg_dx = [stride * 4.5, -stride * 4.5, -stride * 4.5, stride * 4.5];
                } else if self.act_ms < SETTLE_PEEK_MS {
                    p.mode = BodyMode::Lie;
                    p.ear_l = 6.0;
                    p.ear_r = 6.0;
                    p.blush = 0.6;
                } else {
                    p.mode = BodyMode::Stand;
                    p.body_squash = 1.14;
                    p.spine_arch = -0.45;
                    p.tail_lift = 16.0;
                }
            }
        }
        p.sanitized()
    }

    /// 这一刻开箱道具的渲染参数。
    pub fn visual(&self) -> OnboardVisual {
        let sec = self.act_ms as f32 / 1000.0;
        match self.act {
            OnboardAct::Package => {
                let (lift, squash, tilt, open, dust, show_cat) = if self.act_ms < PKG_DROP_MS {
                    let t = self.act_ms as f32 / PKG_DROP_MS as f32;
                    (1.0 - t * t, 1.0 + 0.08 * t, 0.0, 0.0, 0.0, false)
                } else if self.act_ms < PKG_LAND_MS {
                    let t = (self.act_ms - PKG_DROP_MS) as f32 / (PKG_LAND_MS - PKG_DROP_MS) as f32;
                    let s = 1.0 - 0.30 * (t * std::f32::consts::PI).sin();
                    let d = (t * std::f32::consts::PI).sin();
                    (0.0, s, 0.0, 0.0, d, false)
                } else if self.act_ms < PKG_PAUSE_MS {
                    (0.0, 1.0, 0.0, 0.0, 0.0, false)
                } else if self.act_ms < PKG_SHAKE_MS {
                    let t =
                        (self.act_ms - PKG_PAUSE_MS) as f32 / (PKG_SHAKE_MS - PKG_PAUSE_MS) as f32;
                    // 越晃越剧烈，且箱子随内部冲撞轻微鼓胀
                    let amp = 4.5 + 9.5 * t;
                    let tilt = (t * 5.0 * std::f32::consts::PI).sin() * amp;
                    let bulge = 1.0 + 0.08 * (t * 10.0 * std::f32::consts::PI).sin().abs() * t;
                    (0.0, bulge, tilt, 0.0, 0.25 * t, false)
                } else {
                    let t =
                        (self.act_ms - PKG_SHAKE_MS) as f32 / (PKG_OPEN_MS - PKG_SHAKE_MS) as f32;
                    // 前 40% 盖子猛地弹开，同时猫惊恐炸毛从箱子里蹦出！
                    let open = (t / 0.42).clamp(0.0, 1.0);
                    let recoil = 1.0 - 0.14 * ((t * 2.0).min(1.0) * std::f32::consts::PI).sin();
                    let dust = (1.0 - t).clamp(0.0, 1.0) * 0.9;
                    (0.0, recoil, 0.0, open, dust, open >= 0.35)
                };
                OnboardVisual {
                    show_cat,
                    package: Some(PackageVisual {
                        lift,
                        squash,
                        tilt,
                        open,
                        dust,
                        offset_x: 0.0,
                        show_label: true,
                        in_front_of_cat: !show_cat,
                    }),
                    tag: None,
                    call: None,
                }
            }
            OnboardAct::Flee | OnboardAct::Calm => OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: None,
            },
            OnboardAct::Nameplate => {
                let engrave = (self.engrave_ms as f32 / ENGRAVE_ANIM_MS as f32).clamp(0.0, 1.0);
                let tilt = if engrave < 1.0 {
                    (engrave * std::f32::consts::PI * 2.0).sin() * 4.0
                } else {
                    0.0
                };
                OnboardVisual {
                    show_cat: true,
                    package: Some(PackageVisual {
                        lift: 0.0,
                        squash: 1.0,
                        tilt: 0.0,
                        open: 1.0,
                        dust: 0.0,
                        offset_x: -36.0,
                        show_label: true,
                        in_front_of_cat: false,
                    }),
                    tag: Some(TagVisual {
                        name: if self.name_draft.is_empty() && !self.name_focused {
                            "点铭牌开始刻".to_string()
                        } else {
                            self.name_draft.clone()
                        },
                        engrave,
                        tilt,
                        dimmed: !self.name_focused,
                    }),
                    call: None,
                }
            }
            OnboardAct::Call => OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: Some(CallVisual {
                    phase: sec * if self.call_busy { 2.4 } else { 1.1 },
                    signal: self.signal,
                    calling: self.call_busy,
                }),
            },
            OnboardAct::Settle => OnboardVisual {
                show_cat: true,
                package: Some(PackageVisual {
                    lift: 0.0,
                    squash: 1.0,
                    tilt: 0.0,
                    open: 1.0,
                    dust: 0.0,
                    offset_x: 0.0,
                    show_label: true,
                    in_front_of_cat: self.act_ms >= SETTLE_DRAG_MS && self.act_ms < SETTLE_PEEK_MS,
                }),
                tag: None,
                call: None,
            },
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

    fn progress_flags(&self, done: bool) -> OnboardProgressFlags {
        OnboardProgressFlags {
            calmed: self.calmed,
            named: self.named,
            called: self.called,
            done,
        }
    }

    fn enter_act(&mut self, act: OnboardAct, cursor: Option<Point>, area: Rect, size: Point) {
        self.act = act;
        self.act_ms = 0;
        self.shiver_ms = 0;
        self.idle_ms = 0;
        self.outro_ms = None;
        self.move_start = self.cur_pos;
        match act {
            OnboardAct::Package => {
                self.cur_pos = self.box_pos;
                self.move_start = self.box_pos;
                self.speech = None;
            }
            OnboardAct::Flee => {
                self.nest = farthest_corner(area, size, cursor);
                self.facing_left = self.nest.x < self.cur_pos.x;
                self.speech = None;
            }
            OnboardAct::Calm => {
                self.speech = Some("……你不抓我吗？".to_string());
            }
            OnboardAct::Nameplate => {
                self.cur_pos = self.box_pos;
                self.move_start = self.box_pos;
                self.name_focused = false;
                self.name_draft.clear();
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

/// 主屏底部居中（纸箱落点）。
pub fn box_home(area: Rect, size: Point) -> Point {
    let x = area.x + (area.w - size.x).max(0) / 2;
    let y = (area.bottom() - size.y).max(area.y);
    Point::new(x, y)
}

/// 离光标最远的屏幕底角；光标未知时默认右下角。
pub fn farthest_corner(area: Rect, size: Point, cursor: Option<Point>) -> Point {
    let left = Point::new(area.x, (area.bottom() - size.y).max(area.y));
    let right = Point::new(
        (area.right() - size.x).max(area.x),
        (area.bottom() - size.y).max(area.y),
    );
    match cursor {
        Some(c) => {
            let dl = (c.x - (left.x + size.x / 2)).abs();
            let dr = (c.x - (right.x + size.x / 2)).abs();
            if dl > dr { left } else { right }
        }
        None => right,
    }
}

/// 真实猫咪竖腿舔毛节律生成器：
/// 每一舔分为“低头凑近大腿 -> 伸舌向上顺毛拉起 -> 收舌回位微停”三段，
/// `with_pause` 开启时每舔 3 下停顿半拍（眼神仍锁定大腿），避免呆板定格或舌头一直耷拉。
/// 返回 `(head_dip, head_dx, head_dy, head_tilt, tongue_out, lick_phase, leg_push, eye_open)`。
pub(crate) fn groom_lick_cycle(
    sec: f32,
    stroke_secs: f32,
    phase_offset: f32,
    with_pause: bool,
) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    let smooth = |t: f32| {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    let t_total = sec + phase_offset * stroke_secs;
    let u = if with_pause {
        let bout = stroke_secs * 3.65;
        let in_bout = t_total.rem_euclid(bout);
        if in_bout >= stroke_secs * 3.0 {
            let p = ((in_bout - stroke_secs * 3.0) / (stroke_secs * 0.65)).clamp(0.0, 1.0);
            let breathe = (p * std::f32::consts::PI).sin();
            return (
                0.78 - 0.02 * breathe,
                0.0,
                -1.5 - 0.8 * breathe,
                2.5 + 1.5 * breathe,
                0.0,
                0.0,
                0.0,
                0.66,
            );
        }
        (in_bout / stroke_secs).fract()
    } else {
        (t_total / stroke_secs).fract()
    };

    if u < 0.24 {
        // 1. 低头凑近大腿根，眼睛微眯，舌头顺势探出
        let s = smooth(u / 0.24);
        let tongue = smooth((u - 0.08) / 0.16) * 0.95;
        (
            lerp(0.78, 0.98, s),
            lerp(0.0, -5.5, s),
            lerp(-1.5, 5.0, s),
            lerp(2.5, -9.0, s),
            tongue,
            lerp(-1.2, -0.6, s),
            s * 0.35,
            lerp(0.64, 0.14, s),
        )
    } else if u < 0.62 {
        // 2. 向上顺毛舔一长下：头顺着大腿上扬，舌头贴毛上刷后利落收回，大腿轻微弹动
        let t = (u - 0.24) / 0.38;
        let s = smooth(t);
        let tongue = if t < 0.62 {
            0.95
        } else {
            lerp(0.95, 0.0, smooth((t - 0.62) / 0.38))
        };
        (
            lerp(0.98, 0.72, s),
            lerp(-5.5, 1.5, s),
            lerp(5.0, -4.5, s),
            lerp(-9.0, 6.0, s),
            tongue,
            lerp(-0.6, 1.4, s),
            0.35 + 0.65 * (t * std::f32::consts::PI).sin(),
            lerp(0.14, 0.48, s),
        )
    } else {
        // 3. 收舌回位、微微停顿，眼神仍锁定大腿准备下一舔
        let s = smooth((u - 0.62) / 0.38);
        (
            lerp(0.72, 0.78, s),
            lerp(1.5, 0.0, s),
            lerp(-4.5, -1.5, s),
            lerp(6.0, 2.5, s),
            0.0,
            0.0,
            (1.0 - s) * 0.2,
            lerp(0.48, 0.64, s),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::new(0, 0, 1920, 1040)
    }

    fn size() -> Point {
        Point::new(192, 288)
    }

    fn advance(st: &mut OnboardState, start: u64, ms: u64, cursor: Option<Point>) -> OnboardStep {
        let mut last = OnboardStep::default();
        let mut t = start;
        let end = start + ms;
        while t < end {
            t = (t + 100).min(end);
            let s = st.tick(MonoMs(t), cursor, area(), size(), 1.0);
            if s.move_to.is_some() {
                last.move_to = s.move_to;
            }
            if s.progress.is_some() {
                last.progress = s.progress;
            }
            if s.save_name.is_some() {
                last.save_name = s.save_name;
            }
            if s.save_llm {
                last.save_llm = true;
            }
            if s.finished {
                last.finished = true;
            }
        }
        last
    }

    #[test]
    fn full_five_act_flow_completes_and_writes_configs() {
        let (mut st, start_pos) = OnboardState::new(
            OnboardAct::Package,
            false,
            String::new(),
            area(),
            size(),
            MonoMs(0),
        );
        assert_eq!(start_pos, box_home(area(), size()));
        assert!(!st.visual().show_cat);
        assert!(st.visual().package.is_some());

        // 第一幕结束 -> 进入第二幕逃跑（光标在左侧，猫逃往右下角）。
        advance(&mut st, 0, 2800, Some(Point::new(100, 500)));
        assert_eq!(st.act(), OnboardAct::Flee);
        assert_eq!(st.nest(), Point::new(1920 - 192, 1040 - 288));

        // 逃到角落发抖，说「别、别过来……」。
        advance(&mut st, 2800, 1600, Some(Point::new(100, 500)));
        assert_eq!(st.speech(), Some("别、别过来……"));

        // 光标靠近 300 逻辑像素内 -> 安抚 -> 走回箱边 -> 进入第三幕。
        let near = Point::new(st.nest().x + 96, st.nest().y + 180);
        advance(&mut st, 4400, 200, Some(near));
        assert_eq!(st.act(), OnboardAct::Calm);
        assert_eq!(st.speech(), Some("……你不抓我吗？"));

        let s = advance(&mut st, 4600, 3100, Some(near));
        assert_eq!(st.act(), OnboardAct::Nameplate);
        assert!(s.progress.unwrap().calmed);
        assert!(st.visual().tag.as_ref().unwrap().dimmed);

        // 第三幕取名确认。
        st.handle_input(OnboardInput::FocusNameplate, None, area(), size());
        assert!(!st.visual().tag.as_ref().unwrap().dimmed);
        let s = st.handle_input(
            OnboardInput::ConfirmName {
                name: "小橘".into(),
            },
            None,
            area(),
            size(),
        );
        assert_eq!(s.save_name.as_deref(), Some("小橘"));
        assert_eq!(st.speech(), Some("小橘……是我吗？"));

        // 停留后进入第四幕呼叫喵星。
        advance(&mut st, 7700, 1700, None);
        assert_eq!(st.act(), OnboardAct::Call);
        assert_eq!(st.speech(), Some("喵星……听不见……"));
        assert!(st.visual().call.unwrap().signal < 0.5);

        // 发起呼叫 -> 探活通过 -> 保存 LLM 并进入第五幕。
        st.handle_input(OnboardInput::CallStart, None, area(), size());
        assert!(st.visual().call.unwrap().calling);
        let s = st.handle_input(
            OnboardInput::CallPingResult {
                passed: true,
                ask_keep: false,
                line: "喵星说：欢迎回家，小橘！".into(),
            },
            None,
            area(),
            size(),
        );
        assert!(s.save_llm);
        assert!(st.visual().call.unwrap().signal > 0.5);

        // 停留后进入第五幕落户并结束。
        advance(&mut st, 9400, 2100, None);
        assert_eq!(st.act(), OnboardAct::Settle);
        let s = advance(&mut st, 11500, 5400, None);
        assert!(s.finished);
        assert!(s.progress.unwrap().done);
    }

    #[test]
    fn pause_freezes_timers_and_8s_auto_calms_flee() {
        let (mut st, _) = OnboardState::new(
            OnboardAct::Flee,
            false,
            String::new(),
            area(),
            size(),
            MonoMs(0),
        );
        advance(&mut st, 0, 1600, Some(Point::new(0, 0)));
        assert_eq!(st.act(), OnboardAct::Flee);
        // 锁屏暂停 20 秒，计时不应推进。
        st.set_paused(true, MonoMs(1600));
        advance(&mut st, 1600, 20_000, Some(Point::new(0, 0)));
        assert_eq!(st.act(), OnboardAct::Flee);
        st.set_paused(false, MonoMs(21_600));
        // 恢复后再过 8 秒，自动安抚进入 Calm。
        advance(&mut st, 21_600, 8100, Some(Point::new(0, 0)));
        assert_eq!(st.act(), OnboardAct::Calm);
    }

    #[test]
    fn replay_mode_never_writes_configs_or_progress() {
        let (mut st, _) = OnboardState::new(
            OnboardAct::Nameplate,
            true,
            "旧名字".into(),
            area(),
            size(),
            MonoMs(0),
        );
        let s = st.handle_input(
            OnboardInput::ConfirmName {
                name: "新名字".into(),
            },
            None,
            area(),
            size(),
        );
        assert!(s.save_name.is_none());
        assert!(s.progress.is_none());

        advance(&mut st, 0, 1700, None);
        assert_eq!(st.act(), OnboardAct::Call);
        let s = st.handle_input(
            OnboardInput::CallPingResult {
                passed: true,
                ask_keep: false,
                line: "ok".into(),
            },
            None,
            area(),
            size(),
        );
        assert!(!s.save_llm);
        assert!(s.progress.is_none());
    }

    #[test]
    fn ask_keep_and_three_minute_idle_skip_work() {
        let (mut st, _) = OnboardState::new(
            OnboardAct::Nameplate,
            false,
            String::new(),
            area(),
            size(),
            MonoMs(0),
        );
        // 3 分钟无操作自动跳过取名。
        advance(&mut st, 0, IDLE_SKIP_MS, None);
        assert_eq!(st.speech(), Some("那……先叫我团子吧。"));
        advance(&mut st, IDLE_SKIP_MS, 1700, None);
        assert_eq!(st.act(), OnboardAct::Call);

        // 402/429 后选「先留着」保存配置。
        st.handle_input(OnboardInput::CallStart, None, area(), size());
        let s = st.handle_input(
            OnboardInput::CallPingResult {
                passed: false,
                ask_keep: true,
                line: "喵星电话卡欠费了".into(),
            },
            None,
            area(),
            size(),
        );
        assert!(!s.save_llm);
        assert!(st.ui_snapshot().call_ask_keep);

        let s = st.handle_input(OnboardInput::CallKeep, None, area(), size());
        assert!(s.save_llm);
        assert_eq!(st.speech(), Some("等充上话费再叫你"));
    }

    #[test]
    fn call_act_raises_hind_antenna_and_drops_on_connect_or_skip() {
        let (mut st, _) = OnboardState::new(
            OnboardAct::Call,
            false,
            String::new(),
            area(),
            size(),
            MonoMs(0),
        );
        let idle_pose = st.pose(&Pose::default());
        assert_eq!(idle_pose.mode, BodyMode::Sit);
        assert!(idle_pose.hind_antenna > 0.85);
        assert!(idle_pose.head_dip > 0.6);
        assert!(idle_pose.tongue_out > 0.5);

        st.handle_input(OnboardInput::CallStart, None, area(), size());
        let busy_pose = st.pose(&Pose::default());
        assert_eq!(busy_pose.hind_antenna, 1.0);
        assert_eq!(busy_pose.eye_open, 0.0);
        assert!(busy_pose.tongue_out > 0.9);

        st.handle_input(
            OnboardInput::CallPingResult {
                passed: true,
                ask_keep: false,
                line: "通了".into(),
            },
            None,
            area(),
            size(),
        );
        let connected_pose = st.pose(&Pose::default());
        assert_eq!(connected_pose.hind_antenna, 0.0);
        assert_eq!(connected_pose.tongue_out, 0.0);
        assert!(connected_pose.pupil_scale > 1.1);
        assert!(connected_pose.blush > 0.8);

        let (mut st_skip, _) = OnboardState::new(
            OnboardAct::Call,
            false,
            String::new(),
            area(),
            size(),
            MonoMs(0),
        );
        st_skip.handle_input(OnboardInput::CallSkip, None, area(), size());
        let skip_pose = st_skip.pose(&Pose::default());
        assert_eq!(skip_pose.hind_antenna, 0.0);
        assert_eq!(skip_pose.tongue_out, 0.0);
    }
}

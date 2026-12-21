//! 首次开箱五幕状态机的公开枚举、输入事件、视觉快照与步骤输出类型。

use super::*;

/// 开箱的五幕（第二幕拆成逃跑和安抚两段，便于状态查询与跳转测试）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardAct {
    /// 第一幕：快递包裹落地、晃动、开盖。
    Package,
    /// 第二幕前半：定住、上蹿下跳躲避光标并逐渐减速喘气。
    Flee,
    /// 第二幕后半：被安抚、走回箱边嗅探。
    Calm,
    /// 第三幕：鱼形铭牌取名。
    Nameplate,
    /// 第四幕：抬起后腿天线呼叫喵星。
    Call,
    /// 第五幕：走到目标角落展开猫窝落户。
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
#[derive(Debug, Clone, PartialEq)]
pub enum OnboardInput {
    /// 第一幕便签「换一张」：按给定种子确定性随机切换品种与年龄。
    ShuffleNote { seed: u64 },
    /// 第一幕手动指定便签上的品种与年龄（月龄经 `sanitize_age` 归一化）。
    SetNoteMeta { breed: Breed, age_months: f32 },
    /// 第一幕便签「确认」：立即拆开已落地的包裹（等价于点击箱子）。
    ConfirmNote,
    /// 点击或聚焦铭牌输入框，亮起铭牌。
    FocusNameplate,
    /// 第三幕中文输入法拼音组合敲键（未上屏时的敲字反馈与光标重置）。
    NameComposeTick,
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

#[derive(Debug, Clone, PartialEq)]
pub struct PackageVisual {
    pub lift: f32,
    pub squash: f32,
    pub tilt: f32,
    pub open: f32,
    pub dust: f32,
    pub offset_x: f32,
    pub show_label: bool,
    /// 猫星寄出便签（展示品种与年龄）。
    pub note: Option<String>,
    pub in_front_of_cat: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TagVisual {
    pub name: String,
    pub engrave: f32,
    pub tilt: f32,
    pub erase: f32,
    pub dimmed: bool,
    /// 第三幕聚焦输入时按约 530ms 节拍闪动的光标可见态。
    pub caret_on: bool,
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
    /// 第一幕是否处于允许编辑寄出便签的阶段（仅 `Dropping` / `WaitingClick`）。
    pub can_edit_note: bool,
    pub name_text: String,
    pub name_focused: bool,
    pub call_busy: bool,
    pub call_ask_keep: bool,
    pub hint: String,
}

impl OnboardState {
    /// 供平台层同步原生输入窗。
    pub fn ui_snapshot(&self) -> OnboardUiSnapshot {
        let hint = match self.act {
            OnboardAct::Nameplate if self.outro_ms.is_some() => String::new(),
            OnboardAct::Nameplate if self.nameplate.is_focused() => {
                self.speech.clone().unwrap_or_default()
            }
            OnboardAct::Nameplate => "点铭牌开始刻".to_string(),
            OnboardAct::Call => self.speech.clone().unwrap_or_default(),
            _ => String::new(),
        };
        OnboardUiSnapshot {
            act: self.act,
            can_edit_note: self.act == OnboardAct::Package && self.package.can_edit_note(),
            name_text: self.nameplate.draft().to_string(),
            name_focused: self.nameplate.is_focused(),
            call_busy: self.call_busy,
            call_ask_keep: self.call_ask_keep,
            hint,
        }
    }

    pub(super) fn progress_flags(&self, done: bool) -> OnboardProgressFlags {
        OnboardProgressFlags {
            calmed: self.calmed,
            named: self.named,
            called: self.called,
            done,
        }
    }
}

/// 第一幕便签变更后同步回 `World` 的品种与归一化月龄。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnboardNoteMeta {
    pub breed: Breed,
    pub age_months: f32,
}

/// 一次开箱推进产生的外部动作。
#[derive(Debug, Default)]
pub struct OnboardStep {
    pub move_to: Option<Point>,
    pub progress: Option<OnboardProgressFlags>,
    pub note_meta: Option<OnboardNoteMeta>,
    pub save_name: Option<String>,
    pub save_llm: bool,
    pub entered_act: Option<OnboardAct>,
    pub sound: Option<(crate::sound::SoundCue, f32)>,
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

//! 调试窗口的静态控件 ID、消息常量与字段/动作表定义。

use whisker_platform::debug::{DebugAction, DebugTrigger};
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};

pub(super) const LOG_H_LOGICAL: i32 = 116;
pub(super) const FOOTER_H_LOGICAL: i32 = 48;
pub(super) const CONTENT_H_LOGICAL: i32 = 868;

pub(super) const WM_GETTEXTLENGTH_MSG: u32 = 0x000E;
pub(super) const WM_COPY_MSG: u32 = 0x0301;
pub(super) const BM_GETCHECK_MSG: u32 = 0x00F0;
pub(super) const BM_SETCHECK_MSG: u32 = 0x00F1;
pub(super) const BST_CHECKED_VAL: usize = 1;
pub(super) const EM_SETSEL_MSG: u32 = 0x00B1;
pub(super) const EM_SCROLLCARET_MSG: u32 = 0x00B7;
pub(super) const CB_ADDSTRING_MSG: u32 = 0x0143;
pub(super) const CB_GETCURSEL_MSG: u32 = 0x0147;
pub(super) const CB_SETCURSEL_MSG: u32 = 0x014E;

pub(super) const NUM_DIRECT: usize = 14;
pub(super) const NUM_OVERRIDE: usize = 13;
pub(super) const NUM_EDITS: usize = NUM_DIRECT + NUM_OVERRIDE;
/// 地形位移与日常动作（20）+ 道具演出（9）+ 隐藏实验与回顾（8）= 37 项高密度直触按钮。
pub(super) const NUM_TERRAIN_TRIGGERS: usize = 20;
pub(super) const NUM_PROP_TRIGGERS: usize = 9;
pub(super) const NUM_TRIGGERS: usize = 37;

pub(super) const ID_APPLY: i32 = IDOK.0;
pub(super) const ID_CANCEL: i32 = IDCANCEL.0;
pub(super) const ID_CLEAR: i32 = 4001;
pub(super) const ID_FIX_ENV: i32 = 4010;
pub(super) const ID_FIX_WEIGHTS: i32 = 4011;
pub(super) const ID_SET_TERRAIN: i32 = 4012;
pub(super) const ID_SET_GAZE: i32 = 4013;
pub(super) const ID_PASS_MODE: i32 = 4014;
pub(super) const ID_PASS_NO_EXIT: i32 = 4015;
pub(super) const ID_LOG_EDIT: i32 = 4020;
pub(super) const ID_LOG_CLEAR: i32 = 4021;
pub(super) const ID_LOG_COPY: i32 = 4022;
pub(super) const ID_LOG_HDR: i32 = 4023;
pub(super) const ID_FEEDBACK: i32 = 4024;
pub(super) const ID_HINT: i32 = 4025;
pub(super) const ID_LEGEND: i32 = 4026;
pub(super) const ID_DIRECT_EDIT_BASE: i32 = 4100;
pub(super) const ID_OV_CHK_BASE: i32 = 4200;
pub(super) const ID_OV_EDIT_BASE: i32 = 4300;
pub(super) const ID_TRIGGER_BASE: i32 = 4400;
pub(super) const ID_POMO_BASE: i32 = 4460;
pub(super) const POMO_BTN_Y: i32 = 300;
pub(super) const POMO_BTN_H: i32 = 25;
pub(super) const POMO_BTNS: [(&str, i32, i32, i32, DebugAction); 4] = {
    use DebugAction::*;
    [
        ("番茄 25/5", 644, 64, ID_POMO_BASE, PomodoroStart25),
        ("暂停/继续", 712, 62, ID_POMO_BASE + 1, PomodoroTogglePause),
        ("跳过", 778, 52, ID_POMO_BASE + 2, PomodoroSkip),
        ("停止", 834, 52, ID_POMO_BASE + 3, PomodoroStop),
    ]
};

pub(super) const DIRECT_LABELS: [&str; NUM_DIRECT] = [
    "饥饿",
    "口渴",
    "疲劳",
    "肥胖",
    "健康",
    "肌肉量",
    "开心",
    "先天底色",
    "粘人",
    "好奇",
    "年龄(月)",
    "窗口 X",
    "窗口 Y",
    "最大连跳",
];

pub(super) const OVERRIDE_LABELS: [&str; NUM_OVERRIDE] = [
    "体重 kg",
    "情绪",
    "上跳最高 Y",
    "上跳最远 DX",
    "平跳最小 DX",
    "平跳最大 DX",
    "下跳最高 Y",
    "下跳最远 DX",
    "散步",
    "跳窗",
    "理毛",
    "打哈欠",
    "发呆",
];

pub(super) const TRIGGERS: [(&str, DebugTrigger); NUM_TRIGGERS] = [
    // 组 1：地形位移与日常动作（0..20，4 列 × 5 行）
    ("往左走", DebugTrigger::WalkLeft),
    ("往右走", DebugTrigger::WalkRight),
    ("跳窗", DebugTrigger::JumpWindow),
    ("最高窗", DebugTrigger::JumpHighest),
    ("跳上", DebugTrigger::JumpUp),
    ("跳下", DebugTrigger::JumpDown),
    ("回地面", DebugTrigger::JumpFloor),
    ("看状态", DebugTrigger::ShowStatus),
    ("探头", DebugTrigger::Peek),
    ("理毛", DebugTrigger::Groom),
    ("打哈欠", DebugTrigger::Yawn),
    ("伸懒腰", DebugTrigger::Stretch),
    ("敲键盘", DebugTrigger::Type),
    ("踩奶", DebugTrigger::Knead),
    ("扑一下", DebugTrigger::Pounce),
    ("盯鼠标", DebugTrigger::Watch),
    ("睡觉", DebugTrigger::Sleep),
    ("发呆", DebugTrigger::Idle),
    ("清冷却", DebugTrigger::ClearCooldowns),
    ("刷地形", DebugTrigger::RefreshTerrain),
    // 组 2：道具演出（20..29，3 列 × 3 行）
    ("钻纸箱", DebugTrigger::TogglePeekBox),
    ("毛线球", DebugTrigger::ToggleYarnBall),
    ("晒太阳", DebugTrigger::ToggleSunbath),
    ("猫抓板", DebugTrigger::ToggleScratch),
    ("踩屏幕", DebugTrigger::TriggerPawprints),
    ("小猫窝", DebugTrigger::ToggleNest),
    ("小花盆", DebugTrigger::ToggleDeskPlant),
    ("浇水", DebugTrigger::WaterDeskPlant),
    ("道具复位", DebugTrigger::ResetProps),
    // 组 3：隐藏实验与回顾（29..37，4 列 × 2 行）
    ("喝水打卡", DebugTrigger::DrinkTogether),
    ("心情打卡", DebugTrigger::CycleDailyMood),
    ("呼吸放松", DebugTrigger::ToggleBreathingGuide),
    ("拍贴纸", DebugTrigger::ExportSticker),
    ("激光红点", DebugTrigger::ToggleLaser),
    ("重看开箱", DebugTrigger::ReplayOnboard),
    ("今日回顾", DebugTrigger::DailyReview),
    ("本周周报", DebugTrigger::WeeklyRecap),
];

//! 原生 Win32 可编辑三栏实时数值调试窗口：macOS 15 卡片风格，支持基础数值编辑、复选框临时覆写、调试开关、门控概率只读显示与 18 项动作直触。
//! 故意不带 `WS_EX_NOACTIVATE` 以支持键盘焦点与中文输入法，句柄登记到原子变量供 `focus::foreground` 排除。
//! 子模块导航：窗口创建与 DPI 重建 `lifecycle`、控件布局与快照同步 `layout`、卡片自绘与着色 `paint`、消息处理与表单解析 `handlers`、垂直滚动视口 `scroll`、CLI 快捷入口 `cli_bar`。

use std::{
    cell::{Cell, RefCell},
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_platform::debug::{DebugAction, DebugSnapshot, DebugTrigger};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GA_ROOTOWNER, GetAncestor, IDCANCEL, IDOK, IsDialogMessageW, IsWindow,
    IsWindowVisible, MSG, SW_HIDE, SW_SHOWNORMAL, SendMessageW, SetForegroundWindow, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_MOUSEWHEEL, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use crate::ui::{UiBrushes, UiFonts};

mod cli_bar;
mod handlers;
mod layout;
mod lifecycle;
mod paint;
mod scroll;

use lifecycle::rebuild_for_dpi;
pub(crate) use paint::refresh_appearance;

const DEBUG_CLASS: &str = "VooCatDebugWindow";
const DEBUG_STYLE: WINDOW_STYLE = WINDOW_STYLE(
    WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_CLIPCHILDREN.0,
);
const DEBUG_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0);
const CLIENT_W_LOGICAL: i32 = 924;
const CLIENT_H_LOGICAL: i32 = 676;
const MIN_CLIENT_H_LOGICAL: i32 = 360;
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
pub(super) const NUM_TRIGGERS: usize = 18;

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
pub(super) const ID_POMO_BASE: i32 = 4450;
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
    ("往左走", DebugTrigger::WalkLeft),
    ("往右走", DebugTrigger::WalkRight),
    ("跳上", DebugTrigger::JumpUp),
    ("跳下", DebugTrigger::JumpDown),
    ("连跳最高", DebugTrigger::JumpHighest),
    ("跳回地面", DebugTrigger::JumpFloor),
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
    ("刷新地形", DebugTrigger::RefreshTerrain),
];

/// 可按值复制的控件句柄集合，便于释放 `RefCell` 借用后再调用 Win32 API。
#[derive(Clone, Copy, Default)]
pub(super) struct CtrlSet {
    pub scroll_pane: HWND,
    pub personality_hdr: HWND,
    pub direct_edits: [HWND; NUM_DIRECT],
    pub ov_checks: [HWND; NUM_OVERRIDE],
    pub ov_edits: [HWND; NUM_OVERRIDE],
    pub ov_hints: [HWND; NUM_OVERRIDE],
    pub fix_env: HWND,
    pub fix_weights: HWND,
    pub set_terrain: HWND,
    pub set_gaze: HWND,
    pub pass_mode: HWND,
    pub pass_no_exit: HWND,
    pub pomodoro_lbl: HWND,
    pub memory_lbl: HWND,
    pub telemetry: HWND,
    pub cli_say_edit: HWND,
    pub cli_say_kind_combo: HWND,
    pub cli_micro_combo: HWND,
    pub cli_inst_edit: HWND,
    pub cli_replay_edit: HWND,
    pub log_hdr: HWND,
    pub log_edit: HWND,
    pub btn_log_clear: HWND,
    pub btn_log_copy: HWND,
    pub feedback: HWND,
    pub btn_clear: HWND,
    pub btn_apply: HWND,
}

pub(super) struct DebugWindow {
    pub hwnd: HWND,
    pub fonts: UiFonts,
    pub brushes: UiBrushes,
    pub focused_id: i32,
    pub ctrls: CtrlSet,
    pub visible: bool,
    pub dirty: [bool; NUM_EDITS],
    pub snapshot: Option<DebugSnapshot>,
    pub last_feedback_seq: Option<u64>,
    pub last_log_seq: Option<u64>,
    pub dpi: i32,
    pub outer_w: i32,
    pub min_outer_h: i32,
    pub max_outer_h: i32,
    pub scroll_pos: i32,
    pub wheel_rem: i32,
    pane_cache: Option<paint::PaneBgCache>,
}

impl Drop for DebugWindow {
    fn drop(&mut self) {
        // 先销毁窗口与全部子控件，再随 `fonts`/`brushes` 字段析构释放 GDI 句柄。
        if !self.hwnd.is_invalid() {
            // SAFETY: 窗口句柄由本结构体在主 UI 线程创建并独占持有。
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

pub(super) static DEBUG_HWND: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    pub(super) static DEBUG_WIN: RefCell<Option<DebugWindow>> = const { RefCell::new(None) };
    pub(super) static ACTIONS: RefCell<Vec<DebugAction>> = const { RefCell::new(Vec::new()) };
    pub(super) static SYNCING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn push_action(action: DebugAction) {
    let _ = ACTIONS.try_with(|q| {
        if let Ok(mut guard) = q.try_borrow_mut() {
            guard.push(action);
        }
    });
}

pub(super) unsafe fn is_checked(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: 仅向本进程复选框发送 BM_GETCHECK。
    let state =
        unsafe { SendMessageW(hwnd, BM_GETCHECK_MSG, Some(WPARAM(0)), Some(LPARAM(0))).0 as usize };
    state == BST_CHECKED_VAL
}

/// 判断给定窗口是否属于调试窗口或其子控件，用于前景应用监控过滤。
pub fn is_debug_window(hwnd: HWND) -> bool {
    let raw = DEBUG_HWND.load(Ordering::Relaxed);
    if raw == 0 || hwnd.is_invalid() {
        return false;
    }
    if hwnd.0 as isize == raw {
        return true;
    }
    // SAFETY: GetAncestor 仅读取窗口所有者链。
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }.0 as isize == raw
}

/// 供主消息泵转发 Tab、Enter 与 Esc 对话框导航（仅在窗口可见时拦截）。
pub(crate) fn is_dialog_message(msg: &mut MSG) -> bool {
    let raw = DEBUG_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: 先确认句柄有效且可见，优先按光标位置路由滚轮，再转发对话框导航消息。
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if msg.message == WM_MOUSEWHEEL {
            return scroll::intercept_wheel(hwnd, msg);
        }
        IsDialogMessageW(hwnd, msg).as_bool()
    }
}

/// 切换调试窗口显示状态；首次打开延迟建窗，关闭时仅隐藏并清空未提交脏标记。
pub fn toggle() -> io::Result<()> {
    let existing = DEBUG_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(win) = guard.as_mut() {
            // SAFETY: IsWindow 可安全检查任意 HWND 有效性。
            if unsafe { IsWindow(Some(win.hwnd)).as_bool() } {
                win.visible = !win.visible;
                if !win.visible {
                    win.dirty = [false; NUM_EDITS];
                    win.wheel_rem = 0;
                    win.pane_cache = None;
                }
                return Some((win.hwnd, win.visible));
            }
            win.hwnd = HWND::default();
            DEBUG_HWND.store(0, Ordering::Relaxed);
            *guard = None;
        }
        None
    });

    if let Some((hwnd, visible)) = existing {
        // SAFETY: 释放 RefCell 借用后再调用 ShowWindow/SetForegroundWindow。
        unsafe {
            if visible {
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        return Ok(());
    }

    let win = lifecycle::create_window()?;
    let hwnd = win.hwnd;
    DEBUG_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    DEBUG_WIN.with(|slot| *slot.borrow_mut() = Some(win));
    // SAFETY: 先写入 thread_local 与原子句柄再显示，避免同步消息重入。
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// 当前调试窗口是否正在显示。
pub fn is_open() -> bool {
    DEBUG_WIN
        .try_with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|w| w.visible))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// 仅在调试窗口显示时刷新快照，跳过当前获得焦点或已被用户修改但未应用的输入框。
pub fn update(snap: &DebugSnapshot) {
    let plan = DEBUG_WIN
        .try_with(|slot| {
            let mut guard = slot.try_borrow_mut().ok()?;
            let win = guard.as_mut()?;
            win.snapshot = Some(snap.clone());
            if !win.visible {
                return None;
            }
            let next_seq = snap.feedback.as_ref().map(|(s, _)| *s);
            let update_feedback = next_seq != win.last_feedback_seq;
            if update_feedback {
                win.last_feedback_seq = next_seq;
            }
            let update_log = Some(snap.log.0) != win.last_log_seq;
            if update_log {
                win.last_log_seq = Some(snap.log.0);
            }
            Some((win.ctrls, win.dirty, update_feedback, update_log))
        })
        .ok()
        .flatten();
    let Some((ctrls, dirty, update_feedback, update_log)) = plan else {
        return;
    };
    // SAFETY: DEBUG_WIN 借用已释放，SYNCING 保护可阻止同步 EN_CHANGE 误标脏位。
    unsafe {
        let focused = GetFocus();
        layout::sync_controls(&ctrls, snap, &dirty, focused, update_feedback, update_log);
    }
}

/// 取走用户在调试窗口里产生的所有编辑与动作触发指令。
pub fn drain_actions() -> Vec<DebugAction> {
    ACTIONS
        .try_with(|q| {
            q.try_borrow_mut()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// 退出前释放调试窗口与 GDI 字体资源。
pub fn destroy() {
    let win = DEBUG_WIN
        .try_with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.take()))
        .ok()
        .flatten();
    DEBUG_HWND.store(0, Ordering::Relaxed);
    drop(win);
}

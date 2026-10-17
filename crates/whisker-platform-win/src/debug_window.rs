//! 原生 Win32 可编辑三栏实时数值调试窗口：支持基础数值编辑、复选框临时覆写、调试开关、门控概率只读显示与 17 项动作直触。
//! 故意不带 `WS_EX_NOACTIVATE` 以支持键盘焦点与中文输入法，句柄登记到原子变量供 `focus::foreground` 排除。
//! 子模块导航：DPI 缩放布局与快照同步见 `debug_window/layout.rs`，消息处理与表单解析见 `debug_window/handlers.rs`，垂直滚动视口见 `debug_window/scroll.rs`。

use std::{
    cell::{Cell, RefCell},
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_platform::debug::{DebugAction, DebugSnapshot, DebugTrigger};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, DEFAULT_PITCH, DeleteObject,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, HBRUSH, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GA_ROOTOWNER, GetAncestor, IDCANCEL, IDOK, IsDialogMessageW,
    IsWindow, IsWindowVisible, MSG, SPI_GETWORKAREA, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow,
    SetWindowPos, ShowWindow, SystemParametersInfoW, WNDCLASS_STYLES, WS_CAPTION, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

mod handlers;
mod layout;
mod scroll;

const DEBUG_CLASS: &str = "VooCatDebugWindow";
const CLIENT_W_LOGICAL: i32 = 886;
const CLIENT_H_LOGICAL: i32 = 676;
const MIN_CLIENT_H_LOGICAL: i32 = 360;
pub(super) const LOG_H_LOGICAL: i32 = 116;
pub(super) const FOOTER_H_LOGICAL: i32 = 48;
pub(super) const CONTENT_H_LOGICAL: i32 = 632;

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
pub(super) const ID_DIRECT_EDIT_BASE: i32 = 4100;
pub(super) const ID_OV_CHK_BASE: i32 = 4200;
pub(super) const ID_OV_EDIT_BASE: i32 = 4300;
pub(super) const ID_TRIGGER_BASE: i32 = 4400;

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
#[derive(Clone, Copy)]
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
    pub telemetry: HWND,
    pub log_hdr: HWND,
    pub log_edit: HWND,
    pub btn_log_clear: HWND,
    pub btn_log_copy: HWND,
    pub feedback: HWND,
    pub btn_clear: HWND,
    pub btn_apply: HWND,
}

impl Default for CtrlSet {
    fn default() -> Self {
        Self {
            scroll_pane: HWND::default(),
            personality_hdr: HWND::default(),
            direct_edits: [HWND::default(); NUM_DIRECT],
            ov_checks: [HWND::default(); NUM_OVERRIDE],
            ov_edits: [HWND::default(); NUM_OVERRIDE],
            ov_hints: [HWND::default(); NUM_OVERRIDE],
            fix_env: HWND::default(),
            fix_weights: HWND::default(),
            set_terrain: HWND::default(),
            set_gaze: HWND::default(),
            pass_mode: HWND::default(),
            pass_no_exit: HWND::default(),
            telemetry: HWND::default(),
            log_hdr: HWND::default(),
            log_edit: HWND::default(),
            btn_log_clear: HWND::default(),
            btn_log_copy: HWND::default(),
            feedback: HWND::default(),
            btn_clear: HWND::default(),
            btn_apply: HWND::default(),
        }
    }
}

pub(super) struct DebugWindow {
    pub hwnd: HWND,
    pub font_body: HFONT,
    pub font_bold: HFONT,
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
}

impl Drop for DebugWindow {
    fn drop(&mut self) {
        // SAFETY: 窗口与字体均由本结构体在主 UI 线程创建并独占持有。
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            if !self.font_body.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font_body.0));
                self.font_body = HFONT::default();
            }
            if !self.font_bold.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font_bold.0));
                self.font_bold = HFONT::default();
            }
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
    // SAFETY: 先确认句柄有效且可见，再转发对话框导航消息。
    unsafe {
        IsWindow(Some(hwnd)).as_bool()
            && IsWindowVisible(hwnd).as_bool()
            && IsDialogMessageW(hwnd, msg).as_bool()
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

    let win = create_window()?;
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

fn scale_dpi(logical: i32, dpi: i32) -> i32 {
    ((i64::from(logical) * i64::from(dpi) + 48) / 96) as i32
}

fn create_window() -> io::Result<DebugWindow> {
    let class = to_wide(DEBUG_CLASS);
    let title = to_wide("VooCat 实时数值调试");
    let ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN;
    // SAFETY: 窗口类与字体在失败路径上成对释放，句柄仅在主 UI 线程使用。
    unsafe {
        let inst = HINSTANCE(GetModuleHandleW(None).map_err(to_io)?.0);
        let bg = HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut core::ffi::c_void);
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(handlers::wndproc),
            bg,
        )?;
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let hwnd = CreateWindowExW(
            ex_style,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            work.left + 40,
            work.top + 40,
            CLIENT_W_LOGICAL,
            CLIENT_H_LOGICAL,
            None,
            None,
            Some(inst),
            None,
        )
        .map_err(to_io)?;

        let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: scale_dpi(CLIENT_W_LOGICAL, dpi),
            bottom: scale_dpi(CLIENT_H_LOGICAL, dpi),
        };
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, dpi as u32);
        let mut min_rc = RECT {
            left: 0,
            top: 0,
            right: scale_dpi(CLIENT_W_LOGICAL, dpi),
            bottom: scale_dpi(MIN_CLIENT_H_LOGICAL, dpi),
        };
        let _ = AdjustWindowRectExForDpi(&mut min_rc, style, false, ex_style, dpi as u32);
        let work_w = (work.right - work.left).max(320);
        let work_h = (work.bottom - work.top).max(240);
        let outer_w = (rc.right - rc.left).min(work_w);
        let outer_h = (rc.bottom - rc.top).min(work_h);
        let min_outer_h = (min_rc.bottom - min_rc.top).min(work_h);
        let max_outer_h = work_h.max(min_outer_h);
        let x = (work.right - outer_w - scale_dpi(20, dpi)).max(work.left);
        let y = (work.top + scale_dpi(32, dpi)).min((work.bottom - outer_h).max(work.top));
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            outer_w,
            outer_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );

        let scroll_pane = match scroll::register_and_create_pane(hwnd, inst) {
            Ok(pane) => pane,
            Err(err) => {
                let _ = DestroyWindow(hwnd);
                return Err(err);
            }
        };
        let font_h = -scale_dpi(12, dpi);
        let pitch = (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32;
        let font_body = crate::create_font(
            "Microsoft YaHei UI",
            font_h,
            FW_NORMAL.0 as i32,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            pitch,
        );
        let font_bold = crate::create_font(
            "Microsoft YaHei UI",
            font_h,
            FW_BOLD.0 as i32,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            pitch,
        );
        let ctrls = layout::build_controls(hwnd, scroll_pane, inst, font_body, font_bold, dpi);
        scroll::init_layout(hwnd, &ctrls, dpi);
        Ok(DebugWindow {
            hwnd,
            font_body,
            font_bold,
            ctrls,
            visible: true,
            dirty: [false; NUM_EDITS],
            snapshot: None,
            last_feedback_seq: None,
            last_log_seq: None,
            dpi,
            outer_w,
            min_outer_h,
            max_outer_h,
            scroll_pos: 0,
        })
    }
}

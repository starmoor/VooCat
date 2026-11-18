//! 原生 Win32 可编辑三栏实时数值调试窗口：macOS 15 卡片风格，支持基础数值编辑、复选框临时覆写、调试开关、门控概率只读显示与 18 项动作直触。
//! 故意不带 `WS_EX_NOACTIVATE` 以支持键盘焦点与中文输入法，句柄登记到原子变量供 `focus::foreground` 排除。
//! 子模块导航：控件布局与快照同步 `layout`、卡片自绘与着色 `paint`、消息处理与表单解析 `handlers`、垂直滚动视口 `scroll`。

use std::{
    cell::{Cell, RefCell},
    io,
    sync::atomic::{AtomicIsize, Ordering},
};

use whisker_platform::debug::{DebugAction, DebugSnapshot, DebugTrigger};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GA_ROOTOWNER, GetAncestor, IDCANCEL, IDOK, IsDialogMessageW,
    IsWindow, IsWindowVisible, MSG, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER,
    SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_MOUSEWHEEL, WNDCLASS_STYLES, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiBrushes, UiFonts, apply_window_chrome, cursor_dpi_and_work, init_common_controls,
        outer_size_for_client, scale_dpi, work_area_for_point,
    },
    window_text,
};

mod handlers;
mod layout;
mod paint;
mod scroll;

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
pub(super) const CONTENT_H_LOGICAL: i32 = 736;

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

fn outer_bounds(dpi: i32, work: RECT) -> (i32, i32, i32, i32) {
    let size = |h| outer_size_for_client(CLIENT_W_LOGICAL, h, DEBUG_STYLE, DEBUG_EX_STYLE, dpi);
    let ((rw, rh), (_, mh)) = (size(CLIENT_H_LOGICAL), size(MIN_CLIENT_H_LOGICAL));
    let (ww, wh) = (
        (work.right - work.left).max(320),
        (work.bottom - work.top).max(240),
    );
    let min_h = mh.min(wh);
    (rw.min(ww), rh.min(wh), min_h, wh.max(min_h))
}

/// 销毁调试窗口的 8 个顶层子控件（`scroll_pane` 会级联销毁其内部全部子控件）。
unsafe fn destroy_top_ctrls(c: &CtrlSet) {
    for h in [
        c.scroll_pane,
        c.log_hdr,
        c.btn_log_clear,
        c.btn_log_copy,
        c.log_edit,
        c.feedback,
        c.btn_clear,
        c.btn_apply,
    ] {
        if !h.is_invalid() {
            // SAFETY: 句柄由本线程创建且已校验非空。
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// 跨不同 DPI 显示器拖动时按新 DPI 重建字体与子控件，保留快照、未提交脏输入与相对滚动位置。
pub(super) unsafe fn rebuild_for_dpi(hwnd: HWND, new_dpi: i32, suggested: RECT) {
    let prev = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            if w.dpi == new_dpi {
                return None;
            }
            Some((w.ctrls, w.dpi, w.scroll_pos, w.dirty, w.snapshot.clone()))
        })
        .ok()
        .flatten();
    let Some((old_ctrls, old_dpi, old_pos, prev_dirty, prev_snap)) = prev else {
        return;
    };
    let old_max = unsafe { scroll::max_scroll(old_ctrls.scroll_pane, old_dpi) };
    let ratio = if old_max > 0 {
        (old_pos as f32 / old_max as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut dirty_texts: Vec<(usize, String)> = Vec::new();
    for (i, &is_dirty) in prev_dirty.iter().enumerate() {
        if is_dirty {
            let h = if i < NUM_DIRECT {
                old_ctrls.direct_edits[i]
            } else {
                old_ctrls.ov_edits[i - NUM_DIRECT]
            };
            dirty_texts.push((i, unsafe { window_text(h) }));
        }
    }
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let inst = HINSTANCE(module.0);
    let Ok(new_pane) = (unsafe { scroll::register_and_create_pane(hwnd, inst) }) else {
        return;
    };
    let work = work_area_for_point(suggested.left, suggested.top);
    let (outer_w, default_h, min_outer_h, max_outer_h) = outer_bounds(new_dpi, work);
    let suggested_h = suggested.bottom.saturating_sub(suggested.top);
    let target_h = if suggested_h >= min_outer_h {
        suggested_h.min(max_outer_h)
    } else {
        default_h
    };
    let next_fonts = UiFonts::new(new_dpi);
    // SAFETY: 先构建新控件树并在下方先存入 `DEBUG_WIN`，避免旧 `ctrls` 处于已销毁悬空窗口期。
    let new_ctrls = unsafe { layout::build_controls(hwnd, new_pane, inst, &next_fonts, new_dpi) };
    let mut next_fonts = Some(next_fonts);
    let swapped = DEBUG_WIN
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let w = g.as_mut()?;
            let nf = next_fonts.take()?;
            w.dpi = new_dpi;
            w.ctrls = new_ctrls;
            w.focused_id = 0;
            w.outer_w = outer_w;
            w.min_outer_h = min_outer_h;
            w.max_outer_h = max_outer_h;
            w.scroll_pos = 0;
            w.wheel_rem = 0;
            w.pane_cache = None;
            w.dirty = prev_dirty;
            w.last_feedback_seq = None;
            w.last_log_seq = None;
            Some(std::mem::replace(&mut w.fonts, nf))
        })
        .ok()
        .flatten();
    let Some(old_fonts) = swapped else {
        // SAFETY: 提交失败，先销毁未挂接的新子控件再释放 `next_fonts`。
        unsafe { destroy_top_ctrls(&new_ctrls) };
        drop(next_fonts);
        return;
    };
    // SAFETY: `w.ctrls` 与 `w.fonts` 已切换，此时先销毁旧子控件再释放 `old_fonts`。
    unsafe { destroy_top_ctrls(&old_ctrls) };
    drop(old_fonts);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            outer_w,
            target_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        apply_window_chrome(hwnd);
        scroll::init_layout(hwnd, &new_ctrls, new_dpi);
        let new_max = scroll::max_scroll(new_pane, new_dpi);
        scroll::set_scroll_pos(new_pane, (ratio * new_max as f32).round() as i32);
        if let Some(snap) = prev_snap.as_ref() {
            let clean = [false; NUM_EDITS];
            layout::sync_controls(&new_ctrls, snap, &clean, HWND::default(), true, true);
        }
        for (i, text) in dirty_texts {
            let h = if i < NUM_DIRECT {
                new_ctrls.direct_edits[i]
            } else {
                new_ctrls.ov_edits[i - NUM_DIRECT]
            };
            layout::set_text_guarded(h, &text);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
        let _ = InvalidateRect(Some(new_pane), None, false);
    }
}

fn create_window() -> io::Result<DebugWindow> {
    init_common_controls();
    let class = to_wide(DEBUG_CLASS);
    let title = to_wide("VooCat 实时数值调试");
    let (dpi, work) = cursor_dpi_and_work();
    let (outer_w, outer_h, min_outer_h, max_outer_h) = outer_bounds(dpi, work);
    let x = (work.right - outer_w - scale_dpi(20, dpi)).max(work.left);
    let y = (work.top + scale_dpi(32, dpi)).min((work.bottom - outer_h).max(work.top));
    // SAFETY: 窗口类与字体在失败路径上成对释放，句柄仅在主 UI 线程使用。
    unsafe {
        let inst = HINSTANCE(GetModuleHandleW(None).map_err(to_io)?.0);
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(handlers::wndproc),
            HBRUSH::default(),
        )?;
        let hwnd = CreateWindowExW(
            DEBUG_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            DEBUG_STYLE,
            x,
            y,
            outer_w,
            outer_h,
            None,
            None,
            Some(inst),
            None,
        )
        .map_err(to_io)?;
        apply_window_chrome(hwnd);

        let scroll_pane = scroll::register_and_create_pane(hwnd, inst).inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        let fonts = UiFonts::new(dpi);
        let brushes = UiBrushes::new();
        let ctrls = layout::build_controls(hwnd, scroll_pane, inst, &fonts, dpi);
        scroll::init_layout(hwnd, &ctrls, dpi);
        Ok(DebugWindow {
            hwnd,
            fonts,
            brushes,
            focused_id: 0,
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
            wheel_rem: 0,
            pane_cache: None,
        })
    }
}

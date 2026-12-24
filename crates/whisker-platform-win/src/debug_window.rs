//! 原生 Win32 可编辑三栏实时数值调试窗口：macOS 15 卡片风格，支持基础数值编辑、复选框临时覆写、调试开关、门控概率只读显示与 18 项动作直触。
//! 故意不带 `WS_EX_NOACTIVATE` 以支持键盘焦点与中文输入法，句柄登记到原子变量供 `focus::foreground` 排除。
//! 子模块导航：对外控制入口 `api`、静态常量与动作表 `spec`、窗口创建与 DPI 重建 `lifecycle`、控件布局与快照同步 `layout`、卡片自绘与着色 `paint`、消息处理与表单解析 `handlers`、垂直滚动视口 `scroll`、CLI 快捷入口 `cli_bar`、生理共振 T6 卡片 `bio_card`。

use std::{
    cell::{Cell, RefCell},
    sync::atomic::AtomicIsize,
};

use whisker_platform::debug::{DebugAction, DebugSnapshot};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use crate::ui::{UiBrushes, UiFonts};

mod api;
mod bio_card;
mod cli_bar;
mod handlers;
mod layout;
mod lifecycle;
mod paint;
mod scroll;
mod spec;
use spec::*;

pub(crate) use api::is_dialog_message;
pub use api::{destroy, drain_actions, is_debug_window, is_open, toggle, update};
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
    pub telemetry_left: HWND,
    pub telemetry_right: HWND,
    pub cli_say_edit: HWND,
    pub cli_say_kind_combo: HWND,
    pub cli_micro_combo: HWND,
    pub cli_inst_edit: HWND,
    pub cli_replay_edit: HWND,
    pub bio_banner: HWND,
    pub bio_telemetry_lbl: HWND,
    pub bio_guide_lbl: HWND,
    pub bio_edits: [HWND; bio_card::NUM_BIO_EDITS],
    pub bio_audit_edit: HWND,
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
    pub bio_dirty: [bool; bio_card::NUM_BIO_EDITS],
    pub snapshot: Option<DebugSnapshot>,
    pub last_feedback_seq: Option<u64>,
    pub last_log_seq: Option<u64>,
    pub dpi: i32,
    pub outer_w: i32,
    pub min_outer_h: i32,
    pub max_outer_h: i32,
    pub scroll: crate::ui::scroll_pane::ScrollState,
    pane_cache: Option<crate::ui::scroll_pane::OffscreenBgCache>,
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

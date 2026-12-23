//! 设置面板「高级与数据」分页的界面字体、字号、字重与右键菜单比例实时微调卡片。

use std::cell::RefCell;

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        SurfaceRole, dropdown,
        fonts::{self, FontChoice},
    },
};

use super::super::*;
use super::controls::{Builder, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br};

const CF_UNICODETEXT: u32 = 13;

const SIZE_LABELS: [&str; 8] = [
    "自动", "12 px", "13 px", "14 px", "15 px", "16 px", "17 px", "18 px",
];
const SIZE_VALUES: [Option<i32>; 8] = [
    None,
    Some(12),
    Some(13),
    Some(14),
    Some(15),
    Some(16),
    Some(17),
    Some(18),
];
const WEIGHT_LABELS: [&str; 5] = ["300 细体", "400 常规", "500 中等", "600 半粗", "700 粗体"];
const WEIGHT_VALUES: [u16; 5] = [300, 400, 500, 600, 700];

const MENU_SIZE_LABELS: [&str; 12] = [
    "自动", "15.0 px", "16.0 px", "17.0 px", "17.5 px", "18.0 px", "18.5 px", "19.0 px", "19.5 px",
    "20.0 px", "20.5 px", "21.5 px",
];
const MENU_SIZE_VALUES: [Option<f32>; 12] = [
    None,
    Some(15.0),
    Some(16.0),
    Some(17.0),
    Some(17.5),
    Some(18.0),
    Some(18.5),
    Some(19.0),
    Some(19.5),
    Some(20.0),
    Some(20.5),
    Some(21.5),
];

const MENU_RATIO_LABELS: [&str; 7] = [
    "自动",
    "1.24 紧凑",
    "1.28 略紧",
    "1.32 苹方默认",
    "1.38 均衡",
    "1.46 雅黑默认",
    "1.54 宽松",
];
const MENU_RATIO_VALUES: [Option<f32>; 7] = [
    None,
    Some(1.24),
    Some(1.28),
    Some(1.32),
    Some(1.38),
    Some(1.46),
    Some(1.54),
];

const MENU_OFFSET_LABELS: [&str; 9] = [
    "-2.0 px",
    "-1.5 px",
    "-1.0 px",
    "-0.5 px",
    "0.0 默认",
    "+0.5 px",
    "+1.0 px",
    "+1.5 px",
    "+2.0 px",
];
const MENU_OFFSET_VALUES: [f32; 9] = [-2.0, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0];

const MENU_EMBOLDEN_LABELS: [&str; 5] = [
    "自动",
    "关闭 (0.00)",
    "450 轻粗 (0.18)",
    "中粗 (0.35)",
    "偏粗 (0.55)",
];
const MENU_EMBOLDEN_VALUES: [Option<f32>; 5] =
    [None, Some(0.0), Some(0.18), Some(0.35), Some(0.55)];

const PREVIEW_SAMPLE: &str = "微风拂过桌角，VooCat 2026 陪你专注 25:00 · 清晰度与比例对比";

thread_local! {
    static FONT_CHOICES: RefCell<Vec<FontChoice>> = const { RefCell::new(Vec::new()) };
}

pub(in crate::settings_dialog) fn clear_choices() {
    let _ = FONT_CHOICES.try_with(|c| c.borrow_mut().clear());
}

fn size_index(cur: Option<i32>) -> usize {
    SIZE_VALUES.iter().position(|&v| v == cur).unwrap_or(0)
}

fn weight_index(cur: u16) -> usize {
    WEIGHT_VALUES
        .iter()
        .enumerate()
        .min_by_key(|&(_, &w)| (i32::from(w) - i32::from(cur)).abs())
        .map_or(2, |(i, _)| i)
}

fn opt_f32_index(cur: Option<f32>, values: &[Option<f32>]) -> usize {
    let Some(v) = cur else {
        return 0;
    };
    values
        .iter()
        .enumerate()
        .filter_map(|(i, opt)| opt.map(|x| (i, (x - v).abs())))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(i, _)| i)
}

fn f32_index(cur: f32, values: &[f32]) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - cur).abs().total_cmp(&(**b - cur).abs()))
        .map_or(4, |(i, _)| i)
}

fn auto_size_label() -> String {
    format!("自动（{}px）", fonts::active_profile().body_pt)
}

fn auto_menu_size_label() -> String {
    format!("自动（{:.1}px）", fonts::auto_menu_font_size())
}

fn auto_menu_ratio_label() -> String {
    format!("自动（{:.2}）", fonts::active_profile().menu_item_h_ratio)
}

fn auto_menu_embolden_label() -> String {
    format!("自动（{:.2}）", fonts::auto_menu_embolden())
}

unsafe fn refresh_auto_labels(hwnd: HWND) {
    for (id, label) in [
        (ID_UI_FONT_SIZE, auto_size_label()),
        (ID_MENU_FONT_SIZE, auto_menu_size_label()),
        (ID_MENU_ITEM_RATIO, auto_menu_ratio_label()),
        (ID_MENU_EMBOLDEN, auto_menu_embolden_label()),
    ] {
        if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, id) } {
            unsafe { dropdown::set_item_label(ctrl, 0, &label) };
        }
    }
}

fn preview_status_text(dpi: i32) -> String {
    let face = fonts::active_face();
    let pt = fonts::effective_body_pt();
    let mode = if fonts::active_body_pt().is_some() {
        format!("{pt}px 手动")
    } else {
        format!("{pt}px 自动")
    };
    let st = fonts::context_menu_style();
    let row_h = (st.font_size * st.item_h_ratio).round().clamp(18.0, 32.0);
    let emb = fonts::menu_embolden();
    let w = fonts::active_weight();
    let pct = ((dpi.max(96) as f32 / 96.0) * 100.0).round() as i32;
    format!(
        "当前：{face} · 字重 {w} · 正文 {mode} · 缩放 {pct}%\n右键菜单：字号 {:.1}px · 比例 {:.2}（行高 {:.0}px）· 偏移 {:+.1}px · 微粗 {:.2}",
        st.font_size, st.item_h_ratio, row_h, st.text_y_offset, emb
    )
}

pub(in crate::settings_dialog) unsafe fn populate_font_tuning_card(b: &Builder) {
    let choices = fonts::list_choices();
    let active_key = fonts::active_key();
    let font_idx = choices
        .iter()
        .position(|c| c.key == active_key)
        .unwrap_or(0);
    let labels_owned: Vec<String> = if choices.is_empty() {
        vec![fonts::active_face()]
    } else {
        choices.iter().map(|c| c.label.clone()).collect()
    };
    let label_refs: Vec<&str> = labels_owned.iter().map(String::as_str).collect();
    let _ = FONT_CHOICES.try_with(|c| *c.borrow_mut() = choices);

    let auto_sz = auto_size_label();
    let mut size_labels = SIZE_LABELS;
    size_labels[0] = auto_sz.as_str();

    let auto_msz = auto_menu_size_label();
    let mut menu_size_labels = MENU_SIZE_LABELS;
    menu_size_labels[0] = auto_msz.as_str();

    let auto_mr = auto_menu_ratio_label();
    let mut menu_ratio_labels = MENU_RATIO_LABELS;
    menu_ratio_labels[0] = auto_mr.as_str();

    let auto_me = auto_menu_embolden_label();
    let mut menu_embolden_labels = MENU_EMBOLDEN_LABELS;
    menu_embolden_labels[0] = auto_me.as_str();

    unsafe {
        // Card 2: 界面字体（实时对比）
        b.label(
            ID_SEC_FONT,
            "界面字体（实时对比）",
            br(212, 228, 220, 18),
            true,
        );
        let _ = b.button(
            ID_UI_FONT_COPY,
            "复制参数",
            br(568, 224, 84, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_UI_FONT_RESET,
            "恢复默认",
            br(660, 224, 84, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        b.label(ID_LBL_UI_FONT, "界面字体", br(212, 268, 72, 18), false);
        let _ = b.combo(ID_UI_FONT, br(394, 264, 350, 26), &label_refs, font_idx);
        b.label(ID_LBL_UI_FONT_SIZE, "正文字号", br(212, 308, 68, 18), false);
        let _ = b.combo(
            ID_UI_FONT_SIZE,
            br(290, 304, 170, 26),
            &size_labels,
            size_index(fonts::active_body_pt()),
        );
        b.label(
            ID_LBL_UI_FONT_WEIGHT,
            "界面字重",
            br(488, 308, 68, 18),
            false,
        );
        let _ = b.combo(
            ID_UI_FONT_WEIGHT,
            br(574, 304, 170, 26),
            &WEIGHT_LABELS,
            weight_index(fonts::active_weight()),
        );
        b.label_with(
            ID_UI_FONT_PREVIEW_MAIN,
            PREVIEW_SAMPLE,
            br(212, 346, 532, 22),
            b.fonts.body,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        let sub = preview_status_text(b.dpi);
        b.label_with(
            ID_UI_FONT_PREVIEW_SUB,
            &sub,
            br(212, 372, 532, 38),
            b.fonts.caption,
            SS_NOPREFIX_VAL,
        );

        // Card 3: 右键菜单比例（实时微调）
        b.label(
            ID_SEC_MENU_TUNE,
            "右键菜单比例（实时微调）",
            br(212, 444, 240, 18),
            true,
        );
        b.label(
            ID_LBL_MENU_FONT_SIZE,
            "菜单字号",
            br(212, 482, 68, 18),
            false,
        );
        let _ = b.combo(
            ID_MENU_FONT_SIZE,
            br(290, 478, 170, 26),
            &menu_size_labels,
            opt_f32_index(fonts::active_menu_font_size(), &MENU_SIZE_VALUES),
        );
        b.label(
            ID_LBL_MENU_ITEM_RATIO,
            "行高比例",
            br(488, 482, 68, 18),
            false,
        );
        let _ = b.combo(
            ID_MENU_ITEM_RATIO,
            br(574, 478, 170, 26),
            &menu_ratio_labels,
            opt_f32_index(fonts::active_menu_item_ratio(), &MENU_RATIO_VALUES),
        );
        b.label(
            ID_LBL_MENU_TEXT_OFFSET,
            "垂直偏移",
            br(212, 524, 68, 18),
            false,
        );
        let _ = b.combo(
            ID_MENU_TEXT_OFFSET,
            br(290, 520, 170, 26),
            &MENU_OFFSET_LABELS,
            f32_index(fonts::active_menu_text_y_offset(), &MENU_OFFSET_VALUES),
        );
        b.label(
            ID_LBL_MENU_EMBOLDEN,
            "菜单微粗",
            br(488, 524, 68, 18),
            false,
        );
        let _ = b.combo(
            ID_MENU_EMBOLDEN,
            br(574, 520, 170, 26),
            &menu_embolden_labels,
            opt_f32_index(
                fonts::active_menu_embolden_override(),
                &MENU_EMBOLDEN_VALUES,
            ),
        );
    }
}

unsafe fn set_preview_sub_text(hwnd: HWND, text: &str) {
    if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_UI_FONT_PREVIEW_SUB) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

unsafe fn update_preview_sub(hwnd: HWND) {
    let dpi = with_active(|s| s.dpi).unwrap_or(96);
    unsafe { set_preview_sub_text(hwnd, &preview_status_text(dpi)) };
}

unsafe fn combo_sel(hwnd: HWND, id: i32) -> usize {
    let Some(ctrl) = (unsafe { crate::settings_dialog::get_ctrl(hwnd, id) }) else {
        return 0;
    };
    let raw = unsafe { SendMessageW(ctrl, CB_GETCURSEL_MSG, None, None).0 };
    raw.max(0) as usize
}

unsafe fn set_combo_sel(hwnd: HWND, id: i32, idx: usize) {
    if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, id) } {
        unsafe {
            let _ = SendMessageW(ctrl, CB_SETCURSEL_MSG, Some(WPARAM(idx)), Some(LPARAM(0)));
        }
    }
}

fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    // SAFETY: 标准 Win32 剪贴板写入流程；`SetClipboardData` 成功后所有权移交给系统。
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let dst = GlobalLock(hmem) as *mut u16;
        if dst.is_null() {
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

pub(super) unsafe fn handle_font_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_UI_FONT) };
    let choice = FONT_CHOICES
        .try_with(|c| c.borrow().get(idx).cloned())
        .ok()
        .flatten();
    if let Some(choice) = choice {
        let weight = fonts::active_weight();
        let _ = fonts::select_choice(&choice, weight);
        unsafe {
            refresh_auto_labels(hwnd);
            update_preview_sub(hwnd);
        }
    }
}

pub(super) unsafe fn handle_size_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_UI_FONT_SIZE) };
    let pt = SIZE_VALUES.get(idx).copied().flatten();
    fonts::set_body_pt(pt);
    unsafe {
        refresh_auto_labels(hwnd);
        update_preview_sub(hwnd);
    }
}

pub(super) unsafe fn handle_weight_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_UI_FONT_WEIGHT) };
    let w = WEIGHT_VALUES
        .get(idx)
        .copied()
        .unwrap_or(fonts::DEFAULT_WEIGHT);
    fonts::set_weight(w);
    unsafe {
        refresh_auto_labels(hwnd);
        update_preview_sub(hwnd);
    }
}

pub(super) unsafe fn handle_menu_font_size_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_MENU_FONT_SIZE) };
    let sz = MENU_SIZE_VALUES.get(idx).copied().flatten();
    fonts::set_menu_font_size(sz);
    unsafe { update_preview_sub(hwnd) };
}

pub(super) unsafe fn handle_menu_item_ratio_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_MENU_ITEM_RATIO) };
    let ratio = MENU_RATIO_VALUES.get(idx).copied().flatten();
    fonts::set_menu_item_ratio(ratio);
    unsafe { update_preview_sub(hwnd) };
}

pub(super) unsafe fn handle_menu_text_offset_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_MENU_TEXT_OFFSET) };
    let off = MENU_OFFSET_VALUES.get(idx).copied().unwrap_or(0.0);
    fonts::set_menu_text_y_offset(off);
    unsafe { update_preview_sub(hwnd) };
}

pub(super) unsafe fn handle_menu_embolden_change(hwnd: HWND) {
    let idx = unsafe { combo_sel(hwnd, ID_MENU_EMBOLDEN) };
    let emb = MENU_EMBOLDEN_VALUES.get(idx).copied().flatten();
    fonts::set_menu_embolden_override(emb);
    unsafe { update_preview_sub(hwnd) };
}

pub(super) unsafe fn handle_font_copy(hwnd: HWND) {
    let dpi = with_active(|s| s.dpi).unwrap_or(96);
    let snap = fonts::format_tuning_snapshot(dpi);
    let msg = if copy_text_to_clipboard(hwnd, &snap) {
        format!("已复制到剪贴板（可直接发回固化）：\n{snap}")
    } else {
        format!("剪贴板正忙，当前参数：\n{snap}")
    };
    unsafe { set_preview_sub_text(hwnd, &msg) };
}

pub(super) unsafe fn handle_font_reset(hwnd: HWND) {
    fonts::reset_default();
    let active_key = fonts::active_key();
    let font_idx = FONT_CHOICES
        .try_with(|c| c.borrow().iter().position(|x| x.key == active_key))
        .ok()
        .flatten()
        .unwrap_or(0);
    unsafe {
        set_combo_sel(hwnd, ID_UI_FONT, font_idx);
        set_combo_sel(hwnd, ID_UI_FONT_SIZE, size_index(fonts::active_body_pt()));
        set_combo_sel(
            hwnd,
            ID_UI_FONT_WEIGHT,
            weight_index(fonts::active_weight()),
        );
        set_combo_sel(hwnd, ID_MENU_FONT_SIZE, 0);
        set_combo_sel(hwnd, ID_MENU_ITEM_RATIO, 0);
        set_combo_sel(
            hwnd,
            ID_MENU_TEXT_OFFSET,
            f32_index(0.0, &MENU_OFFSET_VALUES),
        );
        set_combo_sel(hwnd, ID_MENU_EMBOLDEN, 0);
        refresh_auto_labels(hwnd);
        update_preview_sub(hwnd);
    }
}

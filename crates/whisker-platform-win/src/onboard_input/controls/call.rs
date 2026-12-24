//! 首次开箱第四幕（呼叫）浮窗控件创建、自定义字段显隐与模型按钮状态同步。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;

use crate::ui::{SurfaceRole, segmented, widgets::WidgetKind};

use super::super::call_layout::{CALL_SEG, KEY_INPUT, URL_INPUT, call_footer, model_row};
use super::super::*;
use super::{spawn_edit, spawn_owner_btn, spawn_push_btn};

pub(in crate::onboard_input) const fn model_cue_for_planet(sel: usize) -> &'static str {
    match sel {
        0 => "模型（默认 deepseek-flash）",
        1 => "模型（默认 glm-5.4）",
        _ => "模型名（例如 gpt-4o-mini）",
    }
}

pub(in crate::onboard_input) unsafe fn sync_model_buttons(
    pick_btn: HWND,
    fetch_btn: HWND,
    fetch_disabled: bool,
    loading: bool,
    has_models: bool,
) {
    if !fetch_btn.is_invalid() {
        let label = to_wide(if loading { "获取中…" } else { "获取" });
        unsafe {
            let _ = SetWindowTextW(fetch_btn, PCWSTR(label.as_ptr()));
            let _ = EnableWindow(fetch_btn, !fetch_disabled);
        }
    }
    if !pick_btn.is_invalid() {
        unsafe {
            let _ = EnableWindow(pick_btn, has_models && !loading);
        }
    }
}

pub(super) unsafe fn build_call_children(win: &mut OnboardWindow, hinst: HINSTANCE) {
    // 第四幕标题与状态提示均直接绘于 WM_PAINT 磨砂画布，不创建原生 STATIC 以免出现不透明方块。
    win.planet_seg = unsafe {
        segmented::create_segmented(
            win.hwnd,
            hinst,
            (win.fonts.body, win.fonts.semibold),
            win.dpi,
            &segmented::SegmentedSpec {
                labels: &["DeepSeek", "智谱 GLM", "自定义"],
                selected: 0,
                bg: SurfaceRole::Window,
                x: CALL_SEG.x,
                y: CALL_SEG.y,
                w: CALL_SEG.w,
                h: CALL_SEG.h,
                id: ID_PLANET_SEG,
            },
        )
    };
    if win.acrylic {
        unsafe { segmented::set_acrylic(win.planet_seg, true) };
    }
    win.key_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            KEY_INPUT,
            (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            ID_KEY_EDIT,
            "粘贴 API Key",
        )
    };
    win.url_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            URL_INPUT,
            ES_AUTOHSCROLL as u32,
            ID_URL_EDIT,
            "接口地址（https://...）",
        )
    };
    let mrow = model_row(false);
    win.model_edit = unsafe {
        spawn_edit(
            win,
            hinst,
            mrow.input,
            ES_AUTOHSCROLL as u32,
            ID_MODEL_EDIT,
            model_cue_for_planet(0),
        )
    };
    win.model_pick_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "▾",
            mrow.pick_btn,
            ID_MODEL_PICK_BTN,
            ButtonKind::Secondary,
        )
    };
    win.model_fetch_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "获取",
            mrow.fetch_btn,
            ID_MODEL_FETCH_BTN,
            ButtonKind::Secondary,
        )
    };
    let footer = call_footer(false);
    win.console_btn = unsafe {
        spawn_owner_btn(
            win,
            hinst,
            "还没有 Key？",
            footer.console_link,
            ID_CONSOLE_BTN,
            win.fonts.body,
            WidgetKind::Link { bg: None },
        )
    };
    win.keep_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "先留着",
            footer.keep_btn,
            ID_CALL_KEEP,
            ButtonKind::Secondary,
        )
    };
    win.skip_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "以后再说",
            footer.skip_btn,
            IDCANCEL.0,
            ButtonKind::Secondary,
        )
    };
    win.call_btn = unsafe {
        spawn_push_btn(
            win,
            hinst,
            "呼叫",
            footer.call_btn,
            IDOK.0,
            ButtonKind::Primary,
        )
    };
    unsafe {
        let _ = ShowWindow(win.keep_btn, SW_HIDE);
        show_custom_fields(win.console_btn, win.url_edit, false);
        sync_model_buttons(win.model_pick_btn, win.model_fetch_btn, false, false, false);
    }
}

pub(in crate::onboard_input) unsafe fn show_custom_fields(
    console_btn: HWND,
    url_edit: HWND,
    show: bool,
) {
    let cmd = if show { SW_SHOWNORMAL } else { SW_HIDE };
    let _ = unsafe { ShowWindow(url_edit, cmd) };
    let _ = unsafe { ShowWindow(console_btn, if show { SW_HIDE } else { SW_SHOWNORMAL }) };
}

//! 设置面板独立分页「定时提醒」：日程软件式双卡布局（上方表单 + 一键快捷预设芯片，下方整宽日程清单）。
//! 子模块导航：按钮动作响应 `actions`、时间解析与输入校验 `parse`、单元测试 `tests`。

use whisker_platform::settings::{SettingsView, format_reminder_view_row};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, ES_NUMBER, GetDlgItem, SW_HIDE, SW_SHOW, SendMessageW, SetWindowTextW,
    ShowWindow,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{SurfaceRole, invalidate_logical, segmented, set_cue_banner},
};

use super::controls::{
    Builder, PAGE_REMINDERS, R_REM_AT, R_REM_DAYS, R_REM_DEL, R_REM_EVERY, R_REM_HINT, R_REM_LIST,
    R_REM_PRUNE, R_REM_TEXT, R_REM_TOGGLE, R_REM_WINDOW, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br,
};
use super::{
    ID_LBL_REM_AT, ID_LBL_REM_MODE, ID_LBL_REM_SUB, ID_LBL_REM_TEXT, ID_REM_ADD, ID_REM_AT,
    ID_REM_DAYS, ID_REM_DEL, ID_REM_EVERY, ID_REM_HINT, ID_REM_LIST, ID_REM_MODE, ID_REM_P1,
    ID_REM_P2, ID_REM_P3, ID_REM_P4, ID_REM_PRUNE, ID_REM_S1, ID_REM_S2, ID_REM_S3, ID_REM_TEXT,
    ID_REM_TOGGLE, ID_REM_WINDOW, ID_SEC_REM, ID_SEC_REM_NEW, ID_UNIT_EVERY, ID_UNIT_MIN,
    LB_ADDSTRING_MSG, with_active,
};

mod actions;
mod parse;
pub(super) use actions::{
    handle_add_reminder, handle_prune_done_reminders, handle_remove_reminder,
    handle_toggle_reminder,
};
pub(super) use parse::{REM_MODE_DAILY, REM_MODE_INTERVAL, REM_MODE_ONCE, validate_new_reminder};
#[cfg(test)]
use parse::{parse_hhmm, parse_once_minutes, resolve_once_target};

const PRIMARY_PRESET_IDS: [i32; 4] = [ID_REM_P1, ID_REM_P2, ID_REM_P3, ID_REM_P4];
const SUB_PRESET_IDS: [i32; 3] = [ID_REM_S1, ID_REM_S2, ID_REM_S3];

fn primary_presets(mode: usize) -> [(&'static str, &'static str); 4] {
    match mode {
        REM_MODE_DAILY => [
            ("09:00", "09:00"),
            ("12:00", "12:00"),
            ("18:00", "18:00"),
            ("22:00", "22:00"),
        ],
        REM_MODE_ONCE => [
            ("15分后", "15m"),
            ("30分后", "30m"),
            ("1小时后", "60m"),
            ("2小时后", "120m"),
        ],
        _ => [
            ("30 分", "30"),
            ("45 分", "45"),
            ("60 分", "60"),
            ("90 分", "90"),
        ],
    }
}

fn sub_presets(mode: usize) -> [(&'static str, &'static str); 3] {
    if mode == REM_MODE_DAILY {
        [("每天", "每天"), ("工作日", "工作日"), ("周末", "6,7")]
    } else {
        [
            ("全天", ""),
            ("工作 09-18", "09:00-18:00"),
            ("上午 09-12", "09:00-12:00"),
        ]
    }
}

unsafe fn set_ctrl_text(hwnd: HWND, id: i32, text: &str) {
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

/// 更新提醒区域的提示标签文本与强调态并重绘（调用前须确保未持有 `ACTIVE` 借用）。
unsafe fn set_rem_hint(hwnd: HWND, text: &str, is_error: bool) {
    let color_changed = with_active(|s| {
        let prev = s.rem_hint_is_error;
        s.rem_hint_is_error = is_error;
        prev != is_error
    })
    .unwrap_or(false);
    let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), ID_REM_HINT) }) else {
        return;
    };
    if !color_changed && unsafe { crate::window_text(ctrl) } == text {
        return;
    }
    let wide = to_wide(text);
    // SAFETY: 句柄由当前 UI 线程创建且未持有 `ACTIVE` 借用；擦除背景避免旧提示残影。
    unsafe {
        let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
        let _ = InvalidateRect(Some(ctrl), None, true);
    }
}

/// 清空提醒区域的校验提示标签（调用前须确保未持有 `ACTIVE` 借用）。
pub(super) unsafe fn clear_rem_hint(hwnd: HWND) {
    unsafe { set_rem_hint(hwnd, "", false) };
}

/// 创建「定时提醒」独立分页的双卡布局：上方新建日程表单 + 快捷芯片，下方整宽已安排清单。
pub(super) unsafe fn populate_reminders_card(b: &Builder, view: &SettingsView) {
    let seg_fonts = (b.fonts.body, b.fonts.semibold);
    unsafe {
        // Card 0: 新建提醒（日程编辑器）
        b.label(ID_SEC_REM_NEW, "新建提醒", br(212, 56, 88, 18), true);
        b.label_with(
            ID_REM_HINT,
            "",
            R_REM_HINT,
            b.fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.label(ID_LBL_REM_TEXT, "提醒内容", br(212, 94, 68, 18), false);
        b.edit(
            ID_REM_TEXT,
            "",
            R_REM_TEXT,
            ES_AUTOHSCROLL as u32,
            "例如：喝口水、站起来活动 3 分钟、开周会",
        );
        b.label(ID_LBL_REM_MODE, "重复频率", br(212, 132, 68, 18), false);
        let _ = segmented::create_segmented(
            b.hwnd,
            b.inst,
            seg_fonts,
            b.dpi,
            &segmented::SegmentedSpec {
                labels: &["周期循环", "每天定点", "单次日程"],
                selected: 0,
                bg: SurfaceRole::Card,
                x: 288,
                y: 128,
                w: 252,
                h: 26,
                id: ID_REM_MODE,
            },
        );
        let _ = b.button(
            ID_REM_ADD,
            "+ 添加提醒",
            br(636, 128, 108, 26),
            ButtonKind::Primary,
            SurfaceRole::Card,
        );

        // 时间输入行（按模式显示周期或定点）+ 4 个快捷时间芯片
        b.label(ID_UNIT_EVERY, "每隔", br(212, 176, 68, 18), false);
        b.edit(ID_REM_EVERY, "45", R_REM_EVERY, ES_NUMBER as u32, "45");
        b.label(ID_UNIT_MIN, "分钟", br(358, 176, 36, 18), false);
        b.label(ID_LBL_REM_AT, "触发时间", br(212, 176, 68, 18), false);
        b.edit(ID_REM_AT, "", R_REM_AT, ES_AUTOHSCROLL as u32, "09:30");
        let p_labels = primary_presets(REM_MODE_INTERVAL);
        for (idx, ((id, rect), (label, _))) in PRIMARY_PRESET_IDS
            .into_iter()
            .zip([
                br(412, 172, 76, 26),
                br(496, 172, 76, 26),
                br(580, 172, 76, 26),
                br(664, 172, 80, 26),
            ])
            .zip(p_labels)
            .enumerate()
        {
            let _ = idx;
            let _ = b.button(id, label, rect, ButtonKind::Secondary, SurfaceRole::Card);
        }

        // 时段/重复日行 + 3 个快捷芯片
        b.label(ID_LBL_REM_SUB, "生效时段", br(212, 216, 68, 18), false);
        b.edit(
            ID_REM_WINDOW,
            "",
            R_REM_WINDOW,
            ES_AUTOHSCROLL as u32,
            "09:00-18:00",
        );
        b.edit(
            ID_REM_DAYS,
            "",
            R_REM_DAYS,
            ES_AUTOHSCROLL as u32,
            "每天/工作日/1,3,5",
        );
        let s_labels = sub_presets(REM_MODE_INTERVAL);
        for ((id, rect), (label, _)) in SUB_PRESET_IDS
            .into_iter()
            .zip([
                br(454, 212, 74, 26),
                br(536, 212, 100, 26),
                br(644, 212, 100, 26),
            ])
            .zip(s_labels)
        {
            let _ = b.button(id, label, rect, ButtonKind::Secondary, SurfaceRole::Card);
        }

        // Card 1: 已安排的提醒（整宽日程清单 + 顶栏操作）
        b.label(ID_SEC_REM, "已安排的提醒", br(212, 284, 120, 18), true);
        let _ = b.button(
            ID_REM_TOGGLE,
            "停用/启用",
            R_REM_TOGGLE,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_REM_DEL,
            "删除",
            R_REM_DEL,
            ButtonKind::Destructive,
            SurfaceRole::Card,
        );
        let _ = b.button(
            ID_REM_PRUNE,
            "清理已完成",
            R_REM_PRUNE,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let rem_list = b.listbox(ID_REM_LIST, R_REM_LIST);
        for rem in &view.reminders {
            let line = format_reminder_view_row(rem);
            let w = to_wide(&line);
            SendMessageW(
                rem_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
}

/// 点击快捷时间或时段/星期预设芯片时，一键填入对应输入框并给出轻提示。
pub(super) unsafe fn handle_preset_click(hwnd: HWND, id: i32) {
    let mode = with_active(|s| s.rem_mode).unwrap_or(REM_MODE_INTERVAL);
    if let Some(pos) = PRIMARY_PRESET_IDS.iter().position(|&pid| pid == id) {
        let (label, value) = primary_presets(mode)[pos];
        let target = if mode == REM_MODE_INTERVAL {
            ID_REM_EVERY
        } else {
            ID_REM_AT
        };
        unsafe {
            set_ctrl_text(hwnd, target, value);
            set_rem_hint(hwnd, &format!("已填入预设：{label}"), false);
        }
        return;
    }
    if let Some(pos) = SUB_PRESET_IDS.iter().position(|&sid| sid == id) {
        let (label, value) = sub_presets(mode)[pos];
        let target = if mode == REM_MODE_DAILY {
            ID_REM_DAYS
        } else {
            ID_REM_WINDOW
        };
        unsafe {
            set_ctrl_text(hwnd, target, value);
            set_rem_hint(hwnd, &format!("已填入预设：{label}"), false);
        }
    }
}

/// 根据「周期循环 / 每天定点 / 单次日程」分段控件选中态切换可见输入控件、快捷芯片文案与占位提示。
pub(super) unsafe fn sync_mode_ui(hwnd: HWND) {
    let mode = unsafe { GetDlgItem(Some(hwnd), ID_REM_MODE) }
        .map(|ctrl| unsafe { segmented::get_sel(ctrl) })
        .unwrap_or(REM_MODE_INTERVAL);
    let (dpi, on_page) = with_active(|s| {
        s.rem_mode = mode;
        (s.dpi, s.active_page == PAGE_REMINDERS)
    })
    .unwrap_or((96, false));

    let show_interval = if on_page && mode == REM_MODE_INTERVAL {
        SW_SHOW
    } else {
        SW_HIDE
    };
    let show_at = if on_page && mode != REM_MODE_INTERVAL {
        SW_SHOW
    } else {
        SW_HIDE
    };
    let show_days = if on_page && mode == REM_MODE_DAILY {
        SW_SHOW
    } else {
        SW_HIDE
    };
    let show_sub_row = if on_page && mode != REM_MODE_ONCE {
        SW_SHOW
    } else {
        SW_HIDE
    };
    for id in [ID_UNIT_EVERY, ID_REM_EVERY, ID_UNIT_MIN, ID_REM_WINDOW] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = ShowWindow(ctrl, show_interval);
            }
        }
    }
    for id in [ID_LBL_REM_AT, ID_REM_AT] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = ShowWindow(ctrl, show_at);
            }
        }
    }
    if let Ok(at_ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_AT) } {
        let cue = if mode == REM_MODE_DAILY {
            "09:30"
        } else {
            "14:30 或 30m"
        };
        unsafe { set_cue_banner(at_ctrl, cue) };
    }
    if let Ok(days_ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_REM_DAYS) } {
        unsafe {
            let _ = ShowWindow(days_ctrl, show_days);
        }
    }
    for id in [ID_LBL_REM_SUB, ID_REM_S1, ID_REM_S2, ID_REM_S3] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = ShowWindow(ctrl, show_sub_row);
            }
        }
    }
    for (id, (label, _)) in PRIMARY_PRESET_IDS.into_iter().zip(primary_presets(mode)) {
        unsafe { set_ctrl_text(hwnd, id, label) };
    }
    let sub_lbl = if mode == REM_MODE_DAILY {
        "重复日期"
    } else {
        "生效时段"
    };
    unsafe { set_ctrl_text(hwnd, ID_LBL_REM_SUB, sub_lbl) };
    for (id, (label, _)) in SUB_PRESET_IDS.into_iter().zip(sub_presets(mode)) {
        unsafe { set_ctrl_text(hwnd, id, label) };
    }
    unsafe {
        clear_rem_hint(hwnd);
        invalidate_logical(hwnd, dpi, 196, 162, 564, 92);
    }
}

#[cfg(test)]
mod tests;

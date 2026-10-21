//! 调试窗口临时 UI 调参区块（纯内存状态，不写入 `AppSettings`）：字体方案 A、UI 字重与右键菜单不透明度/字号调节。

use std::cell::RefCell;

use whisker_render::ui::{
    controls::ButtonKind,
    menu::{MAX_FONT_SIZE, MIN_FONT_SIZE, MenuStyle},
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    HFONT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_OWNERDRAW, CBN_SELCHANGE, CBS_DROPDOWNLIST, SendMessageW, WINDOW_STYLE,
    WS_CHILD, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, UiBrushes, UiFonts, apply_fonts_to_tree,
        fonts::{self, FontChoice},
        menu_style, reset_menu_style, set_menu_style, spawn_child, theme,
        widgets::{self, WidgetKind},
    },
};

use super::{
    CB_ADDSTRING_MSG, CB_GETCURSEL_MSG, CB_SETCURSEL_MSG, DEBUG_WIN, ID_HINT, SYNCING,
    layout::set_text_if_changed,
};

const ID_UI_FONT_COMBO: i32 = 4500;
const ID_UI_FONT_REFRESH: i32 = 4501;
const ID_UI_ALPHA_DEC: i32 = 4502;
const ID_UI_ALPHA_VAL: i32 = 4503;
const ID_UI_ALPHA_INC: i32 = 4504;
const ID_UI_SIZE_DEC: i32 = 4505;
const ID_UI_SIZE_VAL: i32 = 4506;
const ID_UI_SIZE_INC: i32 = 4507;
const ID_UI_RESET: i32 = 4508;
pub(super) const ID_UI_THEME_STATUS: i32 = 4509;
const ID_UI_WEIGHT_COMBO: i32 = 4510;

const CB_RESETCONTENT_MSG: u32 = 0x014B;
const SS_CENTER_VAL: u32 = 0x0001;
const SS_RIGHT_VAL: u32 = 0x0002;
const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_CENTERIMAGE_VAL: u32 = 0x0200;

const MIN_MENU_ALPHA: u8 = 32;
const ALPHA_STEP: u8 = 10;
const SIZE_STEP: f32 = 0.5;

/// 临时 UI 调参区块的控件句柄。
#[derive(Clone, Copy, Default)]
pub(super) struct UiTuningCtrls {
    pub font_combo: HWND,
    pub weight_combo: HWND,
    pub alpha_val: HWND,
    pub size_val: HWND,
    pub theme_status: HWND,
}

thread_local! {
    static FONT_CHOICES: RefCell<Vec<FontChoice>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
struct PaneCtx {
    pane: HWND,
    inst: HINSTANCE,
    dpi: i32,
}

impl PaneCtx {
    unsafe fn static_text(
        self,
        font: HFONT,
        text: &str,
        extra: u32,
        r: (i32, i32, i32, i32),
        id: i32,
    ) -> HWND {
        let spec = ChildSpec {
            class: "STATIC",
            text,
            style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL | extra),
            x: r.0,
            y: r.1,
            w: r.2,
            h: r.3,
            id,
        };
        unsafe { spawn_child(self.pane, self.inst, font, self.dpi, &spec) }
    }

    unsafe fn btn(self, font: HFONT, text: &str, r: (i32, i32, i32, i32), id: i32) -> HWND {
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32),
            x: r.0,
            y: r.1,
            w: r.2,
            h: r.3,
            id,
        };
        let h = unsafe { spawn_child(self.pane, self.inst, font, self.dpi, &spec) };
        unsafe {
            widgets::attach_widget(
                h,
                WidgetKind::Push {
                    kind: ButtonKind::Secondary,
                    bg: SurfaceRole::Card,
                },
                false,
            );
        }
        h
    }
}

/// 在滚动视口底部构建临时 UI 调参卡片内的全部子控件。
pub(super) unsafe fn build(
    pane: HWND,
    inst: HINSTANCE,
    fonts: &UiFonts,
    dpi: i32,
) -> UiTuningCtrls {
    let ctx = PaneCtx { pane, inst, dpi };
    let body = fonts.caption;
    let bold = fonts.section;
    unsafe {
        ctx.static_text(
            bold,
            "临时 UI 调参（仅内存，不写入设置）",
            SS_CENTERIMAGE_VAL,
            (20, 636, 340, 18),
            0,
        );
        let theme_status = ctx.static_text(
            body,
            "",
            SS_CENTERIMAGE_VAL | SS_RIGHT_VAL,
            (580, 636, 210, 18),
            ID_UI_THEME_STATUS,
        );
        ctx.btn(body, "恢复默认", (806, 634, 78, 22), ID_UI_RESET);

        ctx.static_text(body, "UI 字体", SS_CENTERIMAGE_VAL, (20, 664, 48, 20), 0);
        let combo_spec = ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: WINDOW_STYLE(
                WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
            ),
            x: 70,
            y: 663,
            w: 292,
            h: 200,
            id: ID_UI_FONT_COMBO,
        };
        let font_combo = spawn_child(pane, inst, body, dpi, &combo_spec);
        ctx.btn(body, "刷新", (368, 663, 48, 22), ID_UI_FONT_REFRESH);

        ctx.static_text(
            body,
            "菜单不透明度",
            SS_CENTERIMAGE_VAL,
            (434, 664, 80, 20),
            0,
        );
        ctx.btn(body, "−", (518, 663, 24, 22), ID_UI_ALPHA_DEC);
        let alpha_val = ctx.static_text(
            body,
            "",
            SS_CENTERIMAGE_VAL | SS_CENTER_VAL,
            (544, 664, 96, 20),
            ID_UI_ALPHA_VAL,
        );
        ctx.btn(body, "+", (642, 663, 24, 22), ID_UI_ALPHA_INC);

        ctx.static_text(body, "菜单字号", SS_CENTERIMAGE_VAL, (686, 664, 54, 20), 0);
        ctx.btn(body, "−", (744, 663, 24, 22), ID_UI_SIZE_DEC);
        let size_val = ctx.static_text(
            body,
            "",
            SS_CENTERIMAGE_VAL | SS_CENTER_VAL,
            (770, 664, 58, 20),
            ID_UI_SIZE_VAL,
        );
        ctx.btn(body, "+", (830, 663, 24, 22), ID_UI_SIZE_INC);

        ctx.static_text(body, "UI 字重", SS_CENTERIMAGE_VAL, (20, 692, 48, 20), 0);
        let weight_spec = ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: WINDOW_STYLE(
                WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
            ),
            x: 70,
            y: 691,
            w: 118,
            h: 160,
            id: ID_UI_WEIGHT_COMBO,
        };
        let weight_combo = spawn_child(pane, inst, body, dpi, &weight_spec);
        for &(_, label) in &fonts::WEIGHT_STEPS {
            let wide = to_wide(label);
            SendMessageW(
                weight_combo,
                CB_ADDSTRING_MSG,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        ctx.static_text(
            body,
            "实时作用于全部 Win32 控件与自绘菜单（优先匹配真实字重文件，单文件字体自动轻度合成加粗）",
            SS_CENTERIMAGE_VAL,
            (196, 692, 688, 20),
            ID_HINT,
        );

        ctx.static_text(
            body,
            "字体扫描系统候选、%APPDATA%\\VooCat\\fonts\\（或 VOOCAT_HOME）与程序旁 fonts\\（不改气泡 app.font）；菜单字号仅调文字大小。",
            0,
            (20, 719, 864, 16),
            ID_HINT,
        );

        let ctrls = UiTuningCtrls {
            font_combo,
            weight_combo,
            alpha_val,
            size_val,
            theme_status,
        };
        let _ = populate_font_combo(&ctrls);
        sync_labels(&ctrls);
        ctrls
    }
}

unsafe fn populate_font_combo(c: &UiTuningCtrls) -> usize {
    if c.font_combo.is_invalid() {
        return 0;
    }
    let choices = fonts::scan_choices();
    let active = fonts::active_key();
    let count = choices.len();
    let sel = choices.iter().position(|ch| ch.key == active);
    unsafe {
        SendMessageW(c.font_combo, CB_RESETCONTENT_MSG, None, None);
        for ch in &choices {
            let wide = to_wide(&ch.label);
            SendMessageW(
                c.font_combo,
                CB_ADDSTRING_MSG,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        let target = sel.map_or(usize::MAX, |i| i);
        SendMessageW(c.font_combo, CB_SETCURSEL_MSG, Some(WPARAM(target)), None);
    }
    let _ = FONT_CHOICES.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut() {
            *g = choices;
        }
    });
    count
}

unsafe fn sync_labels(c: &UiTuningCtrls) {
    let st = menu_style();
    let pct = (u32::from(st.bg_alpha) * 100 + 127) / 255;
    unsafe {
        if !c.weight_combo.is_invalid() {
            let idx = fonts::active_weight_index();
            let cur = SendMessageW(c.weight_combo, CB_GETCURSEL_MSG, None, None).0;
            if cur != idx as isize {
                SendMessageW(c.weight_combo, CB_SETCURSEL_MSG, Some(WPARAM(idx)), None);
            }
        }
        set_text_if_changed(c.alpha_val, &format!("{}/255 ({pct}%)", st.bg_alpha));
        set_text_if_changed(c.size_val, &format!("{:.1} px", st.font_size));
        set_text_if_changed(
            c.theme_status,
            &format!("主题：{}（跟随系统）", theme::status_label()),
        );
    }
}

/// 调试窗口重新显示时刷新数值与主题状态文案。
pub(super) fn sync_on_show() {
    let tuning = DEBUG_WIN
        .try_with(|s| s.try_borrow().ok()?.as_ref().map(|w| w.ctrls.ui_tuning))
        .ok()
        .flatten();
    if let Some(c) = tuning {
        unsafe { sync_labels(&c) };
    }
}

/// 处理临时 UI 调参区块的 `WM_COMMAND`；命中本区块控件 ID 时返回 `true`。
pub(super) unsafe fn handle_command(id: i32, notify: u32) -> bool {
    if !(ID_UI_FONT_COMBO..=ID_UI_WEIGHT_COMBO).contains(&id) {
        return false;
    }
    if SYNCING.try_with(|c| c.get()).unwrap_or(false) {
        return true;
    }
    let ctx = DEBUG_WIN
        .try_with(|s| {
            let g = s.try_borrow().ok()?;
            let w = g.as_ref()?;
            Some((w.ctrls.ui_tuning, w.ctrls.feedback))
        })
        .ok()
        .flatten();
    let Some((c, feedback)) = ctx else {
        return true;
    };
    if id == ID_UI_FONT_COMBO && notify == CBN_SELCHANGE {
        let cur = unsafe { SendMessageW(c.font_combo, CB_GETCURSEL_MSG, None, None).0 };
        let choice = usize::try_from(cur).ok().and_then(|idx| {
            FONT_CHOICES
                .try_with(|slot| slot.try_borrow().ok()?.get(idx).cloned())
                .ok()
                .flatten()
        });
        if let Some(choice) = choice {
            match fonts::select(&choice) {
                Ok(msg) => unsafe { set_text_if_changed(feedback, &msg) },
                Err(msg) => unsafe {
                    SendMessageW(c.font_combo, CB_SETCURSEL_MSG, Some(WPARAM(0)), None);
                    set_text_if_changed(feedback, &msg);
                },
            }
        }
        return true;
    }
    if id == ID_UI_WEIGHT_COMBO && notify == CBN_SELCHANGE {
        let cur = unsafe { SendMessageW(c.weight_combo, CB_GETCURSEL_MSG, None, None).0 };
        if let Some(&(weight, _)) = usize::try_from(cur)
            .ok()
            .and_then(|idx| fonts::WEIGHT_STEPS.get(idx))
        {
            let msg = fonts::set_weight(weight);
            unsafe { set_text_if_changed(feedback, &msg) };
        }
        return true;
    }
    if notify != BN_CLICKED {
        return true;
    }
    match id {
        ID_UI_FONT_REFRESH => {
            let n = unsafe { populate_font_combo(&c) };
            unsafe {
                set_text_if_changed(feedback, &format!("已刷新字体列表（共 {n} 项）"))
            };
        }
        ID_UI_ALPHA_DEC | ID_UI_ALPHA_INC => {
            let cur = menu_style();
            let next_alpha = if id == ID_UI_ALPHA_DEC {
                cur.bg_alpha.saturating_sub(ALPHA_STEP).max(MIN_MENU_ALPHA)
            } else {
                cur.bg_alpha.saturating_add(ALPHA_STEP)
            };
            set_menu_style(MenuStyle {
                bg_alpha: next_alpha,
                ..cur
            });
            unsafe {
                sync_labels(&c);
                set_text_if_changed(
                    feedback,
                    &format!("已更新菜单不透明度：{next_alpha}/255（下次弹出右键菜单生效）"),
                );
            }
        }
        ID_UI_SIZE_DEC | ID_UI_SIZE_INC => {
            let cur = menu_style();
            let delta = if id == ID_UI_SIZE_DEC {
                -SIZE_STEP
            } else {
                SIZE_STEP
            };
            let snapped = ((cur.font_size + delta) * 2.0).round() / 2.0;
            let next_size = snapped.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
            set_menu_style(MenuStyle {
                font_size: next_size,
                ..cur
            });
            unsafe {
                sync_labels(&c);
                set_text_if_changed(
                    feedback,
                    &format!("已更新菜单字号：{next_size:.1} px（菜单面板尺寸保持稳定）"),
                );
            }
        }
        ID_UI_RESET => {
            reset_menu_style();
            fonts::reset_default();
            unsafe {
                SendMessageW(c.font_combo, CB_SETCURSEL_MSG, Some(WPARAM(0)), None);
                SendMessageW(
                    c.weight_combo,
                    CB_SETCURSEL_MSG,
                    Some(WPARAM(fonts::DEFAULT_WEIGHT_INDEX)),
                    None,
                );
                sync_labels(&c);
                set_text_if_changed(feedback, "已恢复默认 UI 字体、字重与菜单参数");
            }
        }
        _ => {}
    }
    true
}

/// 系统主题或 UI 字体切换时热更新调试窗口（重建画刷、可选替换字体并刷新滚动视口）。
pub(crate) fn refresh_appearance(font_changed: bool) {
    let ctx = DEBUG_WIN
        .try_with(|s| {
            let mut g = s.try_borrow_mut().ok()?;
            let w = g.as_mut()?;
            if w.hwnd.is_invalid() {
                return None;
            }
            w.brushes = UiBrushes::new();
            let swap = font_changed.then(|| {
                let old_h = w.fonts.handles();
                let next = UiFonts::new(w.dpi);
                let new_h = next.handles();
                (std::mem::replace(&mut w.fonts, next), old_h, new_h)
            });
            Some((w.hwnd, w.ctrls, w.dpi, swap))
        })
        .ok()
        .flatten();
    let Some((hwnd, ctrls, dpi, swap)) = ctx else {
        return;
    };
    // SAFETY: 借用已释放，句柄为当前 UI 线程调试窗口与滚动视口。
    unsafe {
        if let Some((old_fonts, old_h, new_h)) = swap {
            apply_fonts_to_tree(hwnd, old_h, new_h, dpi);
            drop(old_fonts);
        }
        theme::apply_tree_control_themes(hwnd);
        sync_labels(&ctrls.ui_tuning);
        theme::redraw_window_tree(hwnd);
        if !ctrls.scroll_pane.is_invalid() {
            let _ = RedrawWindow(
                Some(ctrls.scroll_pane),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
    }
}

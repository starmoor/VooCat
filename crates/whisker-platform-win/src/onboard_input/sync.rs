//! 首次开箱输入浮窗的状态同步、窗口拉起与第一幕月龄输入框防回环更新。

use super::*;

/// 在不触发 `EN_CHANGE` 回环的前提下更新第一幕月龄输入框文本（调用期间不持有 `WINDOW` 借用）。
pub(super) fn set_note_age_text(edit: HWND, text: &str) {
    if edit.is_invalid() {
        return;
    }
    let _ = with_window_mut(|w| w.note_syncing_age = true);
    let wide = to_wide(text);
    // SAFETY: 句柄由当前 UI 线程创建且 `RefCell` 借用已释放。
    unsafe {
        let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
    }
    let _ = with_window_mut(|w| w.note_syncing_age = false);
}

/// 按内核期望模式同步开箱输入窗（隐藏、第一幕便签条、第三幕透明铭牌取名层或第四幕 80% 磨砂现代呼叫浮窗）。
pub fn sync(mode: &OnboardUiMode) {
    match mode {
        OnboardUiMode::Hidden => destroy(),
        OnboardUiMode::Package {
            breed,
            breed_label,
            age_tenths,
            anchor,
        } => {
            ensure_window(ActiveKind::Package, *anchor);
            let idx = breed_index(breed);
            let btn_text = breed_button_label(breed_label, idx);
            let delta = with_window_mut(|w| {
                if w.kind != ActiveKind::Package {
                    return None;
                }
                w.note_breed_idx = idx;
                let breed_dirty = if w.note_breed_label != btn_text {
                    w.note_breed_label.clone_from(&btn_text);
                    Some((w.note_breed_btn, btn_text.clone()))
                } else {
                    None
                };
                let age_dirty = if w.note_age_tenths != *age_tenths {
                    w.note_age_tenths = *age_tenths;
                    Some((w.note_age_edit, format_age_tenths(*age_tenths)))
                } else {
                    None
                };
                Some((breed_dirty, age_dirty))
            })
            .flatten();
            if let Some((breed_dirty, age_dirty)) = delta {
                if let Some((btn, text)) = breed_dirty
                    && !btn.is_invalid()
                {
                    let wide = to_wide(&text);
                    // SAFETY: 句柄有效且无 `RefCell` 借用。
                    unsafe {
                        let _ = SetWindowTextW(btn, PCWSTR(wide.as_ptr()));
                        let _ = InvalidateRect(Some(btn), None, false);
                    }
                }
                if let Some((edit, text)) = age_dirty
                    && !edit.is_invalid()
                {
                    // SAFETY: `GetFocus` 仅查询当前线程焦点句柄；用户正在编辑时不覆盖。
                    let focused = unsafe { GetFocus() } == edit;
                    if !focused {
                        set_note_age_text(edit, &text);
                    }
                }
            }
        }
        OnboardUiMode::Nameplate { hint, anchor } => {
            ensure_window(ActiveKind::Nameplate, *anchor);
            // 第三幕所有提示语均已由小猫头上卡通气泡承载，铭牌下方永不显示方形原生文字框。
            let _ = nameplate_shows_hint(hint);
        }
        OnboardUiMode::Call {
            busy,
            ask_keep,
            hint,
            anchor,
            models,
        } => {
            ensure_window(ActiveKind::Call, *anchor);
            let delta = with_window_mut(|w| {
                let mut hint_dirty = None;
                if w.last_hint != *hint {
                    w.last_hint.clone_from(hint);
                    w.model_hint.clear();
                    hint_dirty = Some((w.hwnd, w.dpi, call_footer(w.custom).hint));
                }
                let mut models_btns = None;
                if models.seq != w.last_models_seq {
                    w.last_models_seq = models.seq;
                    w.models_loading = models.loading;
                    w.models.clone_from(&models.models);
                    w.model_hint.clone_from(&models.hint);
                    hint_dirty = Some((w.hwnd, w.dpi, call_footer(w.custom).hint));
                    models_btns = Some((
                        w.model_pick_btn,
                        w.model_fetch_btn,
                        w.models_loading,
                        !w.models.is_empty(),
                    ));
                }
                let btns = if w.last_busy != *busy || w.last_ask_keep != *ask_keep {
                    w.last_busy = *busy;
                    w.last_ask_keep = *ask_keep;
                    Some((w.call_btn, w.keep_btn, w.model_fetch_btn, w.models_loading))
                } else {
                    None
                };
                (hint_dirty, btns, models_btns)
            });
            if let Some((hint_dirty, btns, models_btns)) = delta {
                if let Some((hwnd, dpi, r)) = hint_dirty {
                    // SAFETY: 状态提示由 `WM_PAINT` 直接绘制在 80% 磨砂画布上，局部失效即可无闪烁更新。
                    unsafe { invalidate_logical(hwnd, dpi, r.x, r.y, r.w, r.h) };
                }
                if let Some((call_btn, keep_btn, fetch_btn, loading)) = btns {
                    // SAFETY: 控件句柄有效且无 RefCell 借用跨越 Win32 调用。
                    unsafe {
                        let _ = EnableWindow(call_btn, !*busy);
                        let _ =
                            ShowWindow(keep_btn, if *ask_keep { SW_SHOWNORMAL } else { SW_HIDE });
                        let _ = EnableWindow(keep_btn, *ask_keep && !*busy);
                        let _ = EnableWindow(fetch_btn, !*busy && !loading);
                    }
                }
                if let Some((pick_btn, fetch_btn, loading, has_models)) = models_btns {
                    unsafe {
                        controls::sync_model_buttons(
                            pick_btn,
                            fetch_btn,
                            loading || *busy,
                            loading,
                            has_models,
                        );
                    }
                }
            }
        }
    }
}

fn ensure_window(kind: ActiveKind, anchor: Point) {
    let alive = with_window(|w| {
        // SAFETY: 仅查询句柄是否仍有效。
        w.kind == kind && !w.hwnd.is_invalid() && unsafe { IsWindow(Some(w.hwnd)).as_bool() }
    })
    .unwrap_or(false);
    if alive {
        return;
    }
    destroy();
    if let Some(win) = create_window(kind, anchor) {
        ONBOARD_HWND.store(win.hwnd.0 as isize, Ordering::Relaxed);
        let (hwnd, focus_edit) = (
            win.hwnd,
            (kind == ActiveKind::Nameplate).then_some(win.name_edit),
        );
        WINDOW.with(|cell| *cell.borrow_mut() = Some(win));
        let show_cmd = if kind == ActiveKind::Package {
            SW_SHOWNOACTIVATE
        } else {
            SW_SHOWNORMAL
        };
        // SAFETY: 新建窗口句柄有效；第一幕免抢焦点弹出，第三幕打开即自动聚焦隐形 EDIT。
        unsafe {
            let _ = ShowWindow(hwnd, show_cmd);
            if let Some(edit) = focus_edit {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(edit));
                let _ = HideCaret(Some(edit));
            }
        }
    }
}

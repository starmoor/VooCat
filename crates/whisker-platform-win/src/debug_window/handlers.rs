//! 调试窗口的消息过程、脏标记追踪、复选框即时生效、严格表单解析与动作直触分发。

use std::sync::atomic::Ordering;

use whisker_core::{
    behavior::WindowPassMode,
    geom::Point,
    stats::{Needs, Personality},
    terrain::MAX_JUMP_HOPS,
    world::DebugOverrides,
};
use whisker_platform::debug::{DebugAction, DebugEdit, DebugSnapshot, OverrideField};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CBN_SELCHANGE, DefWindowProcW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, MINMAXINFO,
    SW_HIDE, SendMessageW, ShowWindow, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_MOUSEWHEEL, WM_PAINT, WM_SETTINGCHANGE, WM_SIZE,
};

use crate::{
    ui::{DM_GETDEFID, def_id_result, theme},
    window_text,
};

use super::{
    CB_GETCURSEL_MSG, CtrlSet, DEBUG_HWND, DEBUG_WIN, DIRECT_LABELS, EM_SETSEL_MSG, ID_APPLY,
    ID_CANCEL, ID_CLEAR, ID_DIRECT_EDIT_BASE, ID_FIX_ENV, ID_FIX_WEIGHTS, ID_LOG_CLEAR,
    ID_LOG_COPY, ID_LOG_EDIT, ID_OV_CHK_BASE, ID_OV_EDIT_BASE, ID_PASS_MODE, ID_PASS_NO_EXIT,
    ID_SET_GAZE, ID_SET_TERRAIN, ID_TRIGGER_BASE, NUM_DIRECT, NUM_EDITS, NUM_OVERRIDE,
    NUM_TRIGGERS, OVERRIDE_LABELS, POMO_BTNS, SYNCING, TRIGGERS, WM_COPY_MSG, is_checked,
    layout::{scroll_edit_to_end, set_text_if_changed},
    paint, push_action, rebuild_for_dpi, scroll,
};

pub(super) unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint::paint_host(hwnd) };
            LRESULT(0)
        }
        DM_GETDEFID => def_id_result(ID_APPLY),
        WM_DRAWITEM => unsafe { paint::handle_draw_item(lparam.0) }
            .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            unsafe { paint::handle_ctlcolor(msg, wparam.0, lparam.0, false) }
                .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            unsafe { rebuild_for_dpi(hwnd, new_dpi, suggested) };
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe { hide_window(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            DEBUG_HWND.store(0, Ordering::Relaxed);
            let _ = DEBUG_WIN.try_with(|slot| {
                if let Ok(mut g) = slot.try_borrow_mut()
                    && let Some(win) = g.as_mut()
                {
                    win.hwnd = HWND::default();
                    win.visible = false;
                    win.dirty = [false; NUM_EDITS];
                    win.wheel_rem = 0;
                    win.pane_cache = None;
                }
            });
            LRESULT(0)
        }
        WM_SIZE => {
            unsafe { scroll::sync_layout(hwnd) };
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let limits = DEBUG_WIN
                .try_with(|slot| {
                    let g = slot.try_borrow().ok()?;
                    let w = g.as_ref()?;
                    Some((w.outer_w, w.min_outer_h, w.max_outer_h))
                })
                .ok()
                .flatten();
            if let Some((ow, min_h, max_h)) = limits
                && lparam.0 != 0
            {
                let mmi = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = ow;
                mmi.ptMaxTrackSize.x = ow;
                mmi.ptMinTrackSize.y = min_h;
                mmi.ptMaxTrackSize.y = max_h;
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEWHEEL => {
            if unsafe { scroll::handle_wheel(wparam, lparam) } {
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            unsafe { handle_command(hwnd, id, notify) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn hide_window(hwnd: HWND) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            win.visible = false;
            win.dirty = [false; NUM_EDITS];
            win.wheel_rem = 0;
            win.pane_cache = None;
        }
    });
    // SAFETY: 释放 DEBUG_WIN 借用后再隐藏窗口。
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

fn snapshot_ctx() -> Option<(CtrlSet, Option<DebugSnapshot>, [bool; NUM_EDITS])> {
    DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let win = g.as_ref()?;
            Some((win.ctrls, win.snapshot.clone(), win.dirty))
        })
        .ok()
        .flatten()
}

fn set_dirty(idx: usize, val: bool) {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
            && idx < NUM_EDITS
        {
            win.dirty[idx] = val;
        }
    });
}

fn clear_all_dirty() {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            win.dirty = [false; NUM_EDITS];
        }
    });
}

fn clear_override_dirty() {
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(win) = g.as_mut()
        {
            for d in &mut win.dirty[NUM_DIRECT..] {
                *d = false;
            }
        }
    });
}

fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let prev_next = DEBUG_WIN
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let w = g.as_mut()?;
            let prev = w.focused_id;
            let next = if gained {
                id
            } else if prev == id {
                0
            } else {
                prev
            };
            w.focused_id = next;
            (prev != next).then_some((prev, next))
        })
        .ok()
        .flatten();
    if let Some((prev, next)) = prev_next {
        for t in [prev, next] {
            if t == ID_LOG_EDIT {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            } else if t != 0 {
                unsafe { paint::invalidate_pane_edit(t) };
            }
        }
    }
}

unsafe fn handle_command(hwnd: HWND, id: i32, notify: u32) {
    if notify == EN_SETFOCUS || notify == EN_KILLFOCUS {
        update_focus_ring(hwnd, id, notify == EN_SETFOCUS);
        return;
    }
    if notify == EN_CHANGE {
        if SYNCING.try_with(|c| c.get()).unwrap_or(false) {
            return;
        }
        if (ID_DIRECT_EDIT_BASE..ID_DIRECT_EDIT_BASE + NUM_DIRECT as i32).contains(&id) {
            set_dirty((id - ID_DIRECT_EDIT_BASE) as usize, true);
        } else if (ID_OV_EDIT_BASE..ID_OV_EDIT_BASE + NUM_OVERRIDE as i32).contains(&id) {
            set_dirty(NUM_DIRECT + (id - ID_OV_EDIT_BASE) as usize, true);
        }
        return;
    }
    if notify == CBN_SELCHANGE && id == ID_PASS_MODE {
        if !SYNCING.try_with(|c| c.get()).unwrap_or(false) {
            unsafe { submit_toggle(id) };
        }
        return;
    }
    if notify != BN_CLICKED {
        return;
    }
    if id == ID_CANCEL {
        unsafe { hide_window(hwnd) };
        return;
    }
    if id == ID_APPLY {
        unsafe { submit_apply() };
        return;
    }
    if id == ID_CLEAR {
        clear_override_dirty();
        push_action(DebugAction::ClearOverrides);
        return;
    }
    if id == ID_LOG_CLEAR {
        push_action(DebugAction::ClearLog);
        return;
    }
    if id == ID_LOG_COPY {
        if let Some((ctrls, _, _)) = snapshot_ctx()
            && !ctrls.log_edit.is_invalid()
        {
            unsafe {
                SendMessageW(
                    ctrls.log_edit,
                    EM_SETSEL_MSG,
                    Some(WPARAM(0)),
                    Some(LPARAM(-1)),
                );
                SendMessageW(
                    ctrls.log_edit,
                    WM_COPY_MSG,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                scroll_edit_to_end(ctrls.log_edit);
                set_text_if_changed(ctrls.feedback, "已复制调试日志");
            }
        }
        return;
    }
    if (ID_TRIGGER_BASE..ID_TRIGGER_BASE + NUM_TRIGGERS as i32).contains(&id) {
        let (_, trigger) = TRIGGERS[(id - ID_TRIGGER_BASE) as usize];
        push_action(DebugAction::Trigger(trigger));
        return;
    }
    if let Some(&(_, _, _, _, action)) = POMO_BTNS.iter().find(|b| b.3 == id) {
        push_action(action);
        return;
    }
    if SYNCING.try_with(|c| c.get()).unwrap_or(false) {
        return;
    }
    if id == ID_FIX_ENV || id == ID_FIX_WEIGHTS || id == ID_PASS_NO_EXIT {
        unsafe { submit_toggle(id) };
        return;
    }
    if id == ID_SET_TERRAIN || id == ID_SET_GAZE {
        let Some((ctrls, _, _)) = snapshot_ctx() else {
            return;
        };
        let action = if id == ID_SET_TERRAIN {
            DebugAction::SetWindowTerrain(unsafe { is_checked(ctrls.set_terrain) })
        } else {
            DebugAction::SetGazeAction(unsafe { is_checked(ctrls.set_gaze) })
        };
        push_action(action);
        return;
    }
    if (ID_OV_CHK_BASE..ID_OV_CHK_BASE + NUM_OVERRIDE as i32).contains(&id) {
        let oi = (id - ID_OV_CHK_BASE) as usize;
        let Some((ctrls, _, _)) = snapshot_ctx() else {
            return;
        };
        unsafe {
            let checked = is_checked(ctrls.ov_checks[oi]);
            let edit = ctrls.ov_edits[oi];
            let _ = EnableWindow(edit, checked);
            paint::invalidate_pane_edit(ID_OV_EDIT_BASE + oi as i32);
            if checked {
                let _ = SetFocus(Some(edit));
                SendMessageW(edit, EM_SETSEL_MSG, Some(WPARAM(0)), Some(LPARAM(-1)));
            } else {
                set_dirty(NUM_DIRECT + oi, false);
            }
            submit_toggle(id);
        }
    }
}

/// 仅提交已编辑的输入框与当前开关；未改动字段传 `NaN`/`None` 以保留内核实时值，避免过期快照或四舍五入回写。
unsafe fn submit_apply() {
    let Some((ctrls, Some(snap), dirty)) = snapshot_ctx() else {
        return;
    };
    match unsafe { collect_apply_edit(&ctrls, &snap, &dirty) } {
        Ok(edit) => {
            clear_all_dirty();
            push_action(DebugAction::Apply(edit));
        }
        Err(bad) => unsafe {
            set_text_if_changed(ctrls.feedback, &format!("格式错误：{}", bad.join("、")));
        },
    }
}

/// 复选框/下拉框即时生效：不读取也不清除其他输入框的未提交脏值，基础数值与坐标全部保持内核实时值。
unsafe fn submit_toggle(id: i32) {
    let Some((ctrls, Some(snap), dirty)) = snapshot_ctx() else {
        return;
    };
    let fields = snap_override_fields(&snap);
    let toggled_oi = (ID_OV_CHK_BASE..ID_OV_CHK_BASE + NUM_OVERRIDE as i32)
        .contains(&id)
        .then_some((id - ID_OV_CHK_BASE) as usize);
    let mut ov = [None; NUM_OVERRIDE];
    for i in 0..NUM_OVERRIDE {
        if !unsafe { is_checked(ctrls.ov_checks[i]) } {
            continue;
        }
        if toggled_oi == Some(i) && dirty[NUM_DIRECT + i] {
            if let Some(v) = unsafe { parse_f32(ctrls.ov_edits[i]) } {
                set_dirty(NUM_DIRECT + i, false);
                ov[i] = Some(v);
            } else {
                ov[i] = Some(fields[i].value);
            }
        } else {
            ov[i] = Some(fields[i].value);
        }
    }
    let pass_mode = unsafe { read_pass_mode(&ctrls) };
    if id == ID_PASS_MODE {
        unsafe {
            let _ = EnableWindow(ctrls.pass_no_exit, pass_mode.behind_style().is_some());
        }
    }
    let max_jump_hops = (snap.max_jump_hops != MAX_JUMP_HOPS).then_some(snap.max_jump_hops);
    let edit = DebugEdit {
        needs: keep_all_needs(),
        personality: keep_all_personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: unsafe { build_overrides(&ctrls, pass_mode, max_jump_hops, ov) },
    };
    push_action(DebugAction::Apply(edit));
}

fn keep_all_needs() -> Needs {
    Needs {
        hunger: f32::NAN,
        thirst: f32::NAN,
        fatigue: f32::NAN,
        weight: f32::NAN,
        health: f32::NAN,
        muscle: f32::NAN,
        happiness: f32::NAN,
    }
}

fn keep_all_personality() -> Personality {
    Personality {
        temperament: f32::NAN,
        affectionate: f32::NAN,
        curious: f32::NAN,
    }
}

fn snap_override_fields(s: &DebugSnapshot) -> [OverrideField<f32>; NUM_OVERRIDE] {
    [
        s.body_weight_kg,
        s.mood,
        s.up_max_y,
        s.up_max_dx,
        s.hop_min_dx,
        s.hop_max_dx,
        s.down_max_y,
        s.down_max_dx,
        s.ambient[0].weight,
        s.ambient[1].weight,
        s.ambient[2].weight,
        s.ambient[3].weight,
        s.ambient[4].weight,
    ]
}

unsafe fn read_pass_mode(c: &CtrlSet) -> WindowPassMode {
    let cur = unsafe {
        SendMessageW(
            c.pass_mode,
            CB_GETCURSEL_MSG,
            Some(WPARAM(0)),
            Some(LPARAM(0)),
        )
        .0
    };
    WindowPassMode::from_index(
        usize::try_from(cur).unwrap_or_else(|_| WindowPassMode::default().index()),
    )
}

unsafe fn build_overrides(
    c: &CtrlSet,
    window_pass_mode: WindowPassMode,
    max_jump_hops: Option<usize>,
    ov: [Option<f32>; NUM_OVERRIDE],
) -> DebugOverrides {
    DebugOverrides {
        use_fixed_jump_envelope: unsafe { is_checked(c.fix_env) },
        use_fixed_action_weights: unsafe { is_checked(c.fix_weights) },
        window_pass_mode,
        allow_pass_without_exit: unsafe { is_checked(c.pass_no_exit) },
        body_weight_kg: ov[0],
        mood: ov[1],
        max_jump_hops,
        up_max_y: ov[2],
        up_max_dx: ov[3],
        hop_min_dx: ov[4],
        hop_max_dx: ov[5],
        down_max_y: ov[6],
        down_max_dx: ov[7],
        weight_walk: ov[8],
        weight_jump: ov[9],
        weight_groom: ov[10],
        weight_yawn: ov[11],
        weight_idle: ov[12],
    }
}

unsafe fn parse_f32(hwnd: HWND) -> Option<f32> {
    let raw = unsafe { window_text(hwnd) };
    let v: f32 = raw.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

unsafe fn parse_i32(hwnd: HWND) -> Option<i32> {
    let raw = unsafe { window_text(hwnd) };
    raw.trim().parse().ok()
}

unsafe fn collect_apply_edit(
    c: &CtrlSet,
    snap: &DebugSnapshot,
    dirty: &[bool; NUM_EDITS],
) -> Result<DebugEdit, Vec<&'static str>> {
    let mut bad: Vec<&'static str> = Vec::new();
    let mut d = [f32::NAN; 11];
    for i in 0..11 {
        if !dirty[i] {
            continue;
        }
        if let Some(v) = unsafe { parse_f32(c.direct_edits[i]) } {
            d[i] = v;
        } else {
            bad.push(DIRECT_LABELS[i]);
        }
    }

    let pos = if dirty[11] || dirty[12] {
        let px = if dirty[11] {
            match unsafe { parse_i32(c.direct_edits[11]) } {
                Some(v) => v,
                None => {
                    bad.push(DIRECT_LABELS[11]);
                    snap.pos.0
                }
            }
        } else {
            snap.pos.0
        };
        let py = if dirty[12] {
            match unsafe { parse_i32(c.direct_edits[12]) } {
                Some(v) => v,
                None => {
                    bad.push(DIRECT_LABELS[12]);
                    snap.pos.1
                }
            }
        } else {
            snap.pos.1
        };
        Some(Point::new(px, py))
    } else {
        None
    };

    let max_jump_hops = if dirty[13] {
        match unsafe { window_text(c.direct_edits[13]) }
            .trim()
            .parse::<usize>()
        {
            Ok(v) => Some(v),
            Err(_) => {
                bad.push(DIRECT_LABELS[13]);
                None
            }
        }
    } else {
        (snap.max_jump_hops != MAX_JUMP_HOPS).then_some(snap.max_jump_hops)
    };

    let fields = snap_override_fields(snap);
    let mut ov = [None; NUM_OVERRIDE];
    for i in 0..NUM_OVERRIDE {
        if !unsafe { is_checked(c.ov_checks[i]) } {
            continue;
        }
        if !dirty[NUM_DIRECT + i] && fields[i].overridden {
            ov[i] = Some(fields[i].value);
        } else if let Some(v) = unsafe { parse_f32(c.ov_edits[i]) } {
            ov[i] = Some(v);
        } else {
            bad.push(OVERRIDE_LABELS[i]);
        }
    }

    if !bad.is_empty() {
        return Err(bad);
    }

    let pass_mode = unsafe { read_pass_mode(c) };
    Ok(DebugEdit {
        needs: Needs {
            hunger: d[0],
            thirst: d[1],
            fatigue: d[2],
            weight: d[3],
            health: d[4],
            muscle: d[5],
            happiness: d[6],
        },
        personality: Personality {
            temperament: d[7],
            affectionate: d[8],
            curious: d[9],
        },
        age_months: d[10],
        pos,
        overrides: unsafe { build_overrides(c, pass_mode, max_jump_hops, ov) },
    })
}

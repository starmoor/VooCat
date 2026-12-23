//! 调试窗口的严格表单解析、复选框即时生效与覆写参数提交逻辑。

use whisker_core::{
    behavior::WindowPassMode,
    geom::Point,
    stats::{Needs, Personality},
    terrain::MAX_JUMP_HOPS,
    world::DebugOverrides,
};
use whisker_platform::debug::{DebugAction, DebugEdit, DebugSnapshot, OverrideField};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

use crate::window_text;

use super::super::{
    CB_GETCURSEL_MSG, CtrlSet, DIRECT_LABELS, ID_OV_CHK_BASE, ID_PASS_MODE, NUM_DIRECT, NUM_EDITS,
    NUM_OVERRIDE, OVERRIDE_LABELS, is_checked, layout::set_text_if_changed, push_action,
};
use super::{clear_all_dirty, set_dirty, snapshot_ctx};

/// 仅提交已编辑的输入框与当前开关；未改动字段传 `NaN`/`None` 以保留内核实时值，避免过期快照或四舍五入回写。
pub(super) unsafe fn submit_apply() {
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
pub(super) unsafe fn submit_toggle(id: i32) {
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
        boldness: f32::NAN,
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
            boldness: f32::NAN,
        },
        age_months: d[10],
        pos,
        overrides: unsafe { build_overrides(c, pass_mode, max_jump_hops, ov) },
    })
}

//! 调试窗口的受 `SYNCING` 保护只读快照同步与地形遥测文本格式化。

use whisker_platform::debug::{DebugSnapshot, OverrideField};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};
use windows::core::PCWSTR;

use crate::{to_wide, window_text};

use super::super::{
    BM_SETCHECK_MSG, BST_CHECKED_VAL, CB_GETCURSEL_MSG, CB_SETCURSEL_MSG, CtrlSet,
    EM_SCROLLCARET_MSG, EM_SETSEL_MSG, ID_OV_EDIT_BASE, NUM_DIRECT, NUM_EDITS, SYNCING,
    WM_GETTEXTLENGTH_MSG,
    bio_card::{NUM_BIO_EDITS, sync_bio_card},
    is_checked,
    paint::invalidate_pane_edit,
    scroll::is_combo_dropped,
};

struct SyncGuard(bool);

impl SyncGuard {
    fn enter() -> Self {
        Self(SYNCING.try_with(|c| c.replace(true)).unwrap_or(false))
    }
}

impl Drop for SyncGuard {
    fn drop(&mut self) {
        let _ = SYNCING.try_with(|c| c.set(self.0));
    }
}

pub(in crate::debug_window) unsafe fn set_text_if_changed(hwnd: HWND, text: &str) {
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        if window_text(hwnd) == text {
            return;
        }
        let wide = to_wide(text);
        let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
    }
}

pub(in crate::debug_window) unsafe fn set_text_guarded(hwnd: HWND, text: &str) {
    let _guard = SyncGuard::enter();
    unsafe { set_text_if_changed(hwnd, text) };
}

pub(in crate::debug_window) unsafe fn scroll_edit_to_end(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        let end = SendMessageW(hwnd, WM_GETTEXTLENGTH_MSG, Some(WPARAM(0)), Some(LPARAM(0))).0;
        SendMessageW(
            hwnd,
            EM_SETSEL_MSG,
            Some(WPARAM(end as usize)),
            Some(LPARAM(end)),
        );
        SendMessageW(hwnd, EM_SCROLLCARET_MSG, Some(WPARAM(0)), Some(LPARAM(0)));
    }
}

pub(super) unsafe fn set_check_if_changed(hwnd: HWND, checked: bool) {
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        if is_checked(hwnd) == checked {
            return;
        }
        let val = if checked { BST_CHECKED_VAL } else { 0 };
        SendMessageW(hwnd, BM_SETCHECK_MSG, Some(WPARAM(val)), Some(LPARAM(0)));
    }
}

unsafe fn set_combo_if_changed(hwnd: HWND, idx: usize) {
    if hwnd.is_invalid() || unsafe { is_combo_dropped(hwnd) } {
        return;
    }
    unsafe {
        let cur = SendMessageW(hwnd, CB_GETCURSEL_MSG, Some(WPARAM(0)), Some(LPARAM(0))).0;
        if cur != idx as isize {
            SendMessageW(hwnd, CB_SETCURSEL_MSG, Some(WPARAM(idx)), Some(LPARAM(0)));
        }
    }
}

/// 将 `DebugSnapshot` 同步到各控件；调用前须已释放 `DEBUG_WIN` 借用。
pub(in crate::debug_window) unsafe fn sync_controls(
    c: &CtrlSet,
    s: &DebugSnapshot,
    dirty: &[bool; NUM_EDITS],
    bio_dirty: &[bool; NUM_BIO_EDITS],
    focused: HWND,
    update_feedback: bool,
    update_log: bool,
) {
    let _guard = SyncGuard::enter();
    let direct_texts: [String; NUM_DIRECT] = [
        format!("{:.1}", s.hunger),
        format!("{:.1}", s.thirst),
        format!("{:.1}", s.fatigue),
        format!("{:.1}", s.fatness),
        format!("{:.1}", s.health),
        format!("{:.1}", s.muscle),
        format!("{:.1}", s.happiness),
        format!("{:.1}", s.temperament),
        format!("{:.1}", s.affectionate),
        format!("{:.1}", s.curious),
        format!("{:.1}", s.age_months),
        s.pos.0.to_string(),
        s.pos.1.to_string(),
        s.max_jump_hops.to_string(),
    ];
    unsafe {
        set_text_if_changed(
            c.personality_hdr,
            &format!(
                "性格 · {}（活{:.0}/懒{:.0}）",
                s.personality_label, s.effective_lively, s.effective_lazy
            ),
        );
        for i in 0..NUM_DIRECT {
            let h = c.direct_edits[i];
            if focused != h && !dirty[i] {
                set_text_if_changed(h, &direct_texts[i]);
            }
        }
        set_check_if_changed(c.fix_env, s.use_fixed_jump_envelope);
        set_check_if_changed(c.fix_weights, s.use_fixed_action_weights);
        set_check_if_changed(c.set_terrain, s.window_terrain);
        set_check_if_changed(c.set_gaze, s.gaze_action);
        set_combo_if_changed(c.pass_mode, s.window_pass_mode.index());
        set_check_if_changed(c.pass_no_exit, s.allow_pass_without_exit);
        let _ = EnableWindow(c.pass_no_exit, s.window_pass_mode.behind_style().is_some());

        let sync_ov = |oi: usize, field: OverrideField<f32>, val_str: String, hint: &str| {
            set_check_if_changed(c.ov_checks[oi], field.overridden);
            let edit = c.ov_edits[oi];
            let was_enabled = IsWindowEnabled(edit).as_bool();
            if was_enabled != field.overridden {
                let _ = EnableWindow(edit, field.overridden);
                invalidate_pane_edit(ID_OV_EDIT_BASE + oi as i32);
            }
            if !field.overridden || (focused != edit && !dirty[NUM_DIRECT + oi]) {
                set_text_if_changed(edit, &val_str);
            }
            set_text_if_changed(c.ov_hints[oi], hint);
        };

        sync_ov(
            0,
            s.body_weight_kg,
            format!("{:.2}", s.body_weight_kg.value),
            &format!("算 {:.2}kg", s.body_weight_kg.computed),
        );
        sync_ov(
            1,
            s.mood,
            format!("{:.2}", s.mood.value),
            &format!("算 {:+.2}", s.mood.computed),
        );

        let sc = if s.scale.is_finite() && s.scale > 0.0 {
            s.scale
        } else {
            1.0
        };
        let env_fields = [
            s.up_max_y,
            s.up_max_dx,
            s.hop_min_dx,
            s.hop_max_dx,
            s.down_max_y,
            s.down_max_dx,
        ];
        for (i, field) in env_fields.into_iter().enumerate() {
            let phys = (field.value * sc).round() as i32;
            sync_ov(
                2 + i,
                field,
                format!("{:.0}", field.value),
                &format!("={phys}px"),
            );
        }

        for (i, slot) in s.ambient.iter().enumerate() {
            let hint = if !slot.eligible {
                slot.reason.clone()
            } else if let Some(pct) = slot.pct {
                format!("≈{pct:.1}%")
            } else {
                "-".to_string()
            };
            sync_ov(
                8 + i,
                slot.weight,
                format!("{:.2}", slot.weight.value),
                &hint,
            );
        }

        set_text_if_changed(c.pomodoro_lbl, &format!("番茄钟：{}", s.pomodoro_summary));
        set_text_if_changed(c.memory_lbl, &format!("记忆：{}", s.memory_summary));
        set_text_if_changed(c.telemetry_left, &format_telemetry_left(s));
        set_text_if_changed(c.telemetry_right, &format_telemetry_right(s));
        sync_bio_card(c, &s.bio, bio_dirty, focused);
        if update_feedback {
            let msg = s.feedback.as_ref().map_or("", |(_, t)| t.as_str());
            set_text_if_changed(c.feedback, msg);
        }
        if update_log {
            set_text_if_changed(c.log_edit, &s.log.1);
            if focused != c.log_edit {
                scroll_edit_to_end(c.log_edit);
            }
        }
    }
}

fn format_telemetry_left(s: &DebugSnapshot) -> String {
    let highest = s
        .highest_reachable_y
        .map_or_else(|| "无".to_string(), |y| format!("y={y}"));
    let nearest = s.nearest_unreachable.map_or_else(
        || "无".to_string(),
        |(id, y, gap)| format!("#{id} y={y}(差{gap}px)"),
    );
    let mem = match (s.working_set_mb, s.private_mb) {
        (Some(ws), Some(pv)) => format!("{ws:.1} / {pv:.1} MB"),
        _ => "—".to_string(),
    };
    let age = whisker_core::stats::format_age(s.age_months);
    let [aj, af, aa] = s.affect;
    let (id, breed, al) = (&s.id, &s.breed_label, &s.affect_label);
    let (beh, mode, fps, sc) = (&s.behavior, &s.mode, s.fps, s.scale);
    let ((fx, fy), sup, sy, wp, my) = (
        s.foot,
        &s.support_label,
        s.support_y,
        s.window_platforms,
        s.min_jump_y,
    );
    let (hun, thi, fat, hap) = (s.hunger, s.thirst, 100.0 - s.fatigue, s.happiness);
    format!(
        "实例：{id}（{breed} · {age}）\r\n行为：{beh}（{mode}）  瞬时情绪：{al}（开心{aj:.2}/惊恐{af:.2}/愤怒{aa:.2}）\r\n需求：饥{hun:.0} 渴{thi:.0} 精{fat:.0}  长期心境：{hap:.0}  性格：{}（活{:.0}/懒{:.0}）\r\n支撑：{sup} (y={sy})  脚底：({fx}, {fy})  窗台：{wp}\r\n跳跃：min_y={my}  最高：{highest}  最近不可达：{nearest}\r\n性能：FPS {fps:.1}  DPI {sc:.2}x  内存：{mem}",
        s.personality_label, s.effective_lively, s.effective_lazy
    )
}

fn format_telemetry_right(s: &DebugSnapshot) -> String {
    let on_off = |b: bool| if b { "开" } else { "关" };
    let focus = s.focus_app.as_deref().unwrap_or("无");
    let (wt, dnd, gm, pres, wm) = (
        on_off(s.window_terrain),
        on_off(s.do_not_disturb),
        &s.gaze_mode,
        &s.presence,
        s.work_minutes,
    );
    let (cov, peers) = (&s.cover_phase, s.peers);
    let (ew, pl, ms) = (s.engagement_willingness, s.playfulness, s.mood_score);
    let (hp, sl) = (
        if s.hand_play_active {
            s.hand_play_reaction.as_str()
        } else {
            "none"
        },
        if s.stationary_lock { "定" } else { "游" },
    );
    let ws = if s.weather_sync_summary.is_empty() {
        "—"
    } else {
        s.weather_sync_summary.as_str()
    };
    format!(
        "互动：意愿 {ew:.2}  顽皮 {pl:.2}  心情底分 {ms:.2}\r\n逗猫：响应 {hp}  活动锁 {sl}\r\n天气：{ws}\r\n开关：窗顶地形 {wt}  免打扰 {dnd}  眼神 {gm}\r\n在场：{pres}  工作 {wm}m  捂眼 {cov}  同伴 {peers}\r\n前景：{focus}"
    )
}

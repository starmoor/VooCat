//! 调试窗口的三栏 DPI 缩放控件构建与受 `SYNCING` 保护的只读快照同步。

use whisker_core::behavior::{DEFAULT_ALLOW_PASS_WITHOUT_EXIT, WindowPassMode};
use whisker_platform::debug::{DebugSnapshot, OverrideField};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CBS_DROPDOWNLIST, ES_AUTOHSCROLL, ES_NUMBER, SendMessageW, SetWindowTextW,
    WINDOW_STYLE, WS_CHILD, WS_DISABLED, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, UiFonts, spawn_child, theme,
        widgets::{self, WidgetKind},
    },
    window_text,
};

use super::{
    BM_SETCHECK_MSG, BST_CHECKED_VAL, CB_ADDSTRING_MSG, CB_GETCURSEL_MSG, CB_SETCURSEL_MSG,
    CtrlSet, DIRECT_LABELS, EM_SCROLLCARET_MSG, EM_SETSEL_MSG, ID_APPLY, ID_CLEAR,
    ID_DIRECT_EDIT_BASE, ID_FEEDBACK, ID_FIX_ENV, ID_FIX_WEIGHTS, ID_HINT, ID_LEGEND, ID_LOG_CLEAR,
    ID_LOG_COPY, ID_LOG_EDIT, ID_LOG_HDR, ID_OV_CHK_BASE, ID_OV_EDIT_BASE, ID_PASS_MODE,
    ID_PASS_NO_EXIT, ID_SET_GAZE, ID_SET_TERRAIN, ID_TRIGGER_BASE, NUM_DIRECT, NUM_EDITS,
    OVERRIDE_LABELS, POMO_BTN_H, POMO_BTN_Y, POMO_BTNS, SYNCING, TRIGGERS, WM_GETTEXTLENGTH_MSG,
    is_checked,
    paint::{LRect, LX, MX, RX, direct_edit_rect, invalidate_pane_edit, override_edit_rect},
    scroll::is_combo_dropped,
};

const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_CENTERIMAGE_VAL: u32 = 0x0200;
const ES_RIGHT_VAL: u32 = 0x0002;
const ES_MULTILINE_VAL: u32 = 0x0004;
const ES_AUTOVSCROLL_VAL: u32 = 0x0040;
const ES_READONLY_VAL: u32 = 0x0800;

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

struct Builder {
    parent: HWND,
    inst: HINSTANCE,
    body: HFONT,
    bold: HFONT,
    dpi: i32,
}

impl Builder {
    unsafe fn ctrl(
        &self,
        font: HFONT,
        class: &str,
        text: &str,
        style: u32,
        r: LRect,
        id: i32,
    ) -> HWND {
        let spec = ChildSpec {
            class,
            text,
            style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe { spawn_child(self.parent, self.inst, font, self.dpi, &spec) }
    }

    unsafe fn header(&self, text: &str, x: i32, y: i32, w: i32, id: i32) -> HWND {
        let f = SS_NOPREFIX_VAL | SS_CENTERIMAGE_VAL;
        unsafe { self.ctrl(self.bold, "STATIC", text, f, LRect::new(x, y, w, 18), id) }
    }

    unsafe fn label(&self, text: &str, r: LRect, single: bool, id: i32) -> HWND {
        let f = SS_NOPREFIX_VAL | if single { SS_CENTERIMAGE_VAL } else { 0 };
        unsafe { self.ctrl(self.body, "STATIC", text, f, r, id) }
    }

    unsafe fn edit(&self, frame: LRect, id: i32, extra: u32) -> HWND {
        let style = WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_RIGHT_VAL | extra;
        unsafe { self.ctrl(self.body, "EDIT", "", style, frame.edit_inner(), id) }
    }

    unsafe fn checkbox(&self, text: &str, x: i32, y: i32, w: i32, id: i32) -> HWND {
        let st = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let h = unsafe { self.ctrl(self.body, "BUTTON", text, st, LRect::new(x, y, w, 21), id) };
        let kind = WidgetKind::Checkbox {
            bg: SurfaceRole::Card,
        };
        unsafe { widgets::attach_widget(h, kind, false) };
        h
    }

    unsafe fn button(
        &self,
        text: &str,
        r: LRect,
        id: i32,
        kind: ButtonKind,
        bg: SurfaceRole,
    ) -> HWND {
        let font = if matches!(kind, ButtonKind::Primary) {
            self.bold
        } else {
            self.body
        };
        let style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let h = unsafe { self.ctrl(font, "BUTTON", text, style, r, id) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }
}

/// 在滚动子视口内构建左/中/右三栏控件，并在主窗口底部构建固定底栏控件。
pub(super) unsafe fn build_controls(
    host: HWND,
    pane: HWND,
    inst: HINSTANCE,
    fonts: &UiFonts,
    dpi: i32,
) -> CtrlSet {
    let b = Builder {
        parent: pane,
        inst,
        body: fonts.caption,
        bold: fonts.section,
        dpi,
    };
    let footer = Builder {
        parent: host,
        inst,
        body: fonts.caption,
        bold: fonts.section,
        dpi,
    };
    let mut c = CtrlSet {
        scroll_pane: pane,
        ..CtrlSet::default()
    };
    let lr = LRect::new;
    unsafe {
        // 左栏：基础数值 / 性格 / 体重与情绪覆写 / 位置与连跳
        b.header("基础数值 (0-100)", LX, 18, 262, 0);
        for (i, label) in DIRECT_LABELS.iter().enumerate().take(7) {
            let fr = direct_edit_rect(i);
            b.label(label, lr(LX, fr.y + 1, 86, 18), true, 0);
            c.direct_edits[i] = b.edit(fr, ID_DIRECT_EDIT_BASE + i as i32, 0);
        }
        c.personality_hdr = b.header("性格 (0-100)", LX, 220, 262, 0);
        for i in 0..4 {
            let idx = 7 + i;
            let fr = direct_edit_rect(idx);
            b.label(DIRECT_LABELS[idx], lr(LX, fr.y + 1, 86, 18), true, 0);
            c.direct_edits[idx] = b.edit(fr, ID_DIRECT_EDIT_BASE + idx as i32, 0);
        }
        b.header("计算值（勾选=临时覆写）", LX, 352, 262, 0);
        for (i, label) in OVERRIDE_LABELS.iter().enumerate().take(2) {
            let fr = override_edit_rect(i);
            c.ov_checks[i] = b.checkbox(label, LX, fr.y, 88, ID_OV_CHK_BASE + i as i32);
            c.ov_edits[i] = b.edit(fr, ID_OV_EDIT_BASE + i as i32, WS_DISABLED.0);
            c.ov_hints[i] = b.label("", lr(LX + 162, fr.y + 1, 100, 18), true, ID_HINT);
        }
        b.header("位置与连跳", LX, 442, 262, 0);
        for (i, hint) in ["物理 px", "物理 px", "默认 4（1-6）"].iter().enumerate() {
            let idx = 11 + i;
            let fr = direct_edit_rect(idx);
            let extra = if i == 2 { ES_NUMBER as u32 } else { 0 };
            b.label(DIRECT_LABELS[idx], lr(LX, fr.y + 1, 86, 18), true, 0);
            c.direct_edits[idx] = b.edit(fr, ID_DIRECT_EDIT_BASE + idx as i32, extra);
            b.label(hint, lr(LX + 170, fr.y + 1, 92, 18), true, ID_HINT);
        }

        // 中栏：跳跃包络 / 自主动作权重 / 调试开关与穿窗实验
        b.header("跳跃包络（逻辑 px）", MX, 18, 302, 0);
        c.fix_env = b.checkbox(
            "开发期固定包络（关=按体重/肌肉算）",
            MX,
            40,
            302,
            ID_FIX_ENV,
        );
        for i in 0..6 {
            let oi = 2 + i;
            let fr = override_edit_rect(oi);
            c.ov_checks[oi] = b.checkbox(
                OVERRIDE_LABELS[oi],
                MX,
                fr.y,
                114,
                ID_OV_CHK_BASE + oi as i32,
            );
            c.ov_edits[oi] = b.edit(fr, ID_OV_EDIT_BASE + oi as i32, WS_DISABLED.0);
            c.ov_hints[oi] = b.label("", lr(MX + 186, fr.y + 1, 116, 18), true, ID_HINT);
        }
        b.header("自主动作权重（门控 vs 权重）", MX, 228, 302, 0);
        c.fix_weights = b.checkbox(
            "开发期固定权重（关=按性格/状态算）",
            MX,
            250,
            302,
            ID_FIX_WEIGHTS,
        );
        for i in 0..5 {
            let oi = 8 + i;
            let fr = override_edit_rect(oi);
            c.ov_checks[oi] = b.checkbox(
                OVERRIDE_LABELS[oi],
                MX,
                fr.y,
                78,
                ID_OV_CHK_BASE + oi as i32,
            );
            c.ov_edits[oi] = b.edit(fr, ID_OV_EDIT_BASE + oi as i32, WS_DISABLED.0);
            c.ov_hints[oi] = b.label("", lr(MX + 144, fr.y + 1, 158, 18), true, ID_HINT);
        }
        b.header("调试开关（写入设置，默认开启）", MX, 414, 302, 0);
        c.set_terrain = b.checkbox("窗顶地形", MX, 436, 146, ID_SET_TERRAIN);
        c.set_gaze = b.checkbox("眼神配合动作", MX + 150, 436, 152, ID_SET_GAZE);
        b.header("穿窗实验（仅内存，待移除）", MX, 469, 302, 0);
        b.label("遇高窗穿行", lr(MX, 491, 82, 20), true, 0);
        c.pass_mode = b.ctrl(
            b.body,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            lr(MX + 86, 490, 162, 140),
            ID_PASS_MODE,
        );
        for mode in WindowPassMode::ALL {
            let wide = to_wide(mode.label());
            SendMessageW(
                c.pass_mode,
                CB_ADDSTRING_MSG,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        SendMessageW(
            c.pass_mode,
            CB_SETCURSEL_MSG,
            Some(WPARAM(WindowPassMode::default().index())),
            Some(LPARAM(0)),
        );
        c.pass_no_exit = b.checkbox("无出口允许钻入（窗后停驻）", MX, 515, 302, ID_PASS_NO_EXIT);
        set_check_if_changed(c.pass_no_exit, DEFAULT_ALLOW_PASS_WITHOUT_EXIT);
        let _ = EnableWindow(
            c.pass_no_exit,
            WindowPassMode::default().behind_style().is_some(),
        );
        let legend = "说明：勾选数值复选框即启用临时覆写（仅内存），取消回归计算值。\r\n• 自主动作先过门控（冷却/等待/疲劳/免打扰/稳定窗），再按权重抽样。\r\n• 遇高窗穿行仅作用于跳不上的高窗，默认窗后阴影；开启无出口允许钻入后，移开窗口即可揪出小猫。\r\n• 回车或点「应用」生效，Esc 隐藏窗口，可上下滚动或拖边调高。";
        b.label(legend, lr(14, 548, 608, 72), false, ID_LEGEND);

        // 右栏：18 项动作直触 + 遥测
        b.header("动作直触列表", RX, 18, 242, 0);
        for (i, (label, _)) in TRIGGERS.iter().enumerate() {
            let col = (i % 3) as i32;
            let row = (i / 3) as i32;
            let _ = b.button(
                label,
                lr(RX + col * 82, 40 + row * 29, 78, 25),
                ID_TRIGGER_BASE + i as i32,
                ButtonKind::Secondary,
                SurfaceRole::Card,
            );
        }
        b.header("陪伴状态（番茄钟 / 记忆）", RX, 234, 242, 0);
        c.pomodoro_lbl = b.label("番茄钟：空闲", lr(RX, 256, 242, 18), true, 0);
        c.memory_lbl = b.label("记忆：共 0 条", lr(RX, 276, 242, 18), true, 0);
        for &(label, x, w, id, _) in &POMO_BTNS {
            let _ = b.button(
                label,
                lr(x, POMO_BTN_Y, w, POMO_BTN_H),
                id,
                ButtonKind::Secondary,
                SurfaceRole::Card,
            );
        }
        b.header("地形与运行遥测", RX, 352, 242, 0);
        c.telemetry = b.label("", lr(RX, 374, 242, 344), false, 0);

        // 固定日志区与底栏（位置由 scroll 模块在 WM_SIZE 维护）
        c.log_hdr = footer.header("运行与动作日志", 12, 518, 220, ID_LOG_HDR);
        c.btn_log_clear = footer.button(
            "清空日志",
            lr(740, 514, 70, 22),
            ID_LOG_CLEAR,
            ButtonKind::Secondary,
            SurfaceRole::Window,
        );
        c.btn_log_copy = footer.button(
            "复制日志",
            lr(816, 514, 70, 22),
            ID_LOG_COPY,
            ButtonKind::Secondary,
            SurfaceRole::Window,
        );
        let log_style = WS_VSCROLL.0 | ES_MULTILINE_VAL | ES_AUTOVSCROLL_VAL | ES_READONLY_VAL;
        c.log_edit = footer.ctrl(
            footer.body,
            "EDIT",
            "",
            log_style,
            lr(17, 544, 880, 76),
            ID_LOG_EDIT,
        );
        c.feedback = footer.label(
            "就绪：修改后按 Enter 或点「应用」。",
            lr(12, 642, 650, 20),
            true,
            ID_FEEDBACK,
        );
        c.btn_clear = footer.button(
            "清除临时覆写",
            lr(680, 638, 112, 28),
            ID_CLEAR,
            ButtonKind::Secondary,
            SurfaceRole::Window,
        );
        c.btn_apply = footer.button(
            "应用",
            lr(802, 638, 94, 28),
            ID_APPLY,
            ButtonKind::Primary,
            SurfaceRole::Window,
        );
        theme::apply_tree_control_themes(host);
    }
    c
}

pub(super) unsafe fn set_text_if_changed(hwnd: HWND, text: &str) {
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

pub(super) unsafe fn set_text_guarded(hwnd: HWND, text: &str) {
    let _guard = SyncGuard::enter();
    unsafe { set_text_if_changed(hwnd, text) };
}

pub(super) unsafe fn scroll_edit_to_end(hwnd: HWND) {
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

unsafe fn set_check_if_changed(hwnd: HWND, checked: bool) {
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
pub(super) unsafe fn sync_controls(
    c: &CtrlSet,
    s: &DebugSnapshot,
    dirty: &[bool; NUM_EDITS],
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
        set_text_if_changed(c.telemetry, &format_telemetry(s));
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

fn format_telemetry(s: &DebugSnapshot) -> String {
    let highest = s
        .highest_reachable_y
        .map_or_else(|| "无".to_string(), |y| format!("y={y}"));
    let nearest = s.nearest_unreachable.map_or_else(
        || "无".to_string(),
        |(id, y, gap)| format!("#{id} y={y} (差{gap}px)"),
    );
    let on_off = |b: bool| if b { "开" } else { "关" };
    let focus = s.focus_app.as_deref().unwrap_or("无");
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
    let (wt, dnd, gm, pres, wm) = (
        on_off(s.window_terrain),
        on_off(s.do_not_disturb),
        &s.gaze_mode,
        &s.presence,
        s.work_minutes,
    );
    let (cov, peers) = (&s.cover_phase, s.peers);
    format!(
        "实例：{id}（{breed} · {age}）\r\n情绪：{al} J{aj:.2} F{af:.2} A{aa:.2}\r\n行为：{beh}（{mode}）\r\nFPS：{fps:.1}  缩放：{sc:.2}x\r\n脚底：({fx}, {fy})\r\n支撑：{sup} (y={sy})\r\n窗台数：{wp}\r\n顶空下界：min_y={my}\r\n最高可达：{highest}\r\n最近不可达：{nearest}\r\n地形：{wt}  免打扰：{dnd}\r\n眼神：{gm}\r\n在场：{pres}  工作：{wm}m\r\n前景：{focus}\r\n捂眼：{cov}  同伴：{peers}\r\n内存：{mem}"
    )
}

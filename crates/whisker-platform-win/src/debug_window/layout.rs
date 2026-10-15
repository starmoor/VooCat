//! 调试窗口的三栏 DPI 缩放控件构建与受 `SYNCING` 保护的只读快照同步。

use whisker_core::behavior::{DEFAULT_ALLOW_PASS_WITHOUT_EXIT, WindowPassMode};
use whisker_platform::debug::{DebugSnapshot, OverrideField};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CBS_DROPDOWNLIST, ES_AUTOHSCROLL, ES_NUMBER,
    SendMessageW, SetWindowTextW, WINDOW_STYLE, WS_BORDER, WS_CHILD, WS_DISABLED, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;

use crate::{create_child_control, to_wide, window_text};

use super::{
    BM_SETCHECK_MSG, BST_CHECKED_VAL, CB_ADDSTRING_MSG, CB_GETCURSEL_MSG, CB_SETCURSEL_MSG,
    CtrlSet, DIRECT_LABELS, EM_SCROLLCARET_MSG, EM_SETSEL_MSG, ID_APPLY, ID_CLEAR,
    ID_DIRECT_EDIT_BASE, ID_FIX_ENV, ID_FIX_WEIGHTS, ID_LOG_CLEAR, ID_LOG_COPY, ID_LOG_EDIT,
    ID_OV_CHK_BASE, ID_OV_EDIT_BASE, ID_PASS_MODE, ID_PASS_NO_EXIT, ID_SET_GAZE, ID_SET_TERRAIN,
    ID_TRIGGER_BASE, NUM_DIRECT, NUM_EDITS, OVERRIDE_LABELS, SYNCING, TRIGGERS,
    WM_GETTEXTLENGTH_MSG, is_checked, scale_dpi, scroll::is_combo_dropped,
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
        let prev = SYNCING.try_with(|c| c.replace(true)).unwrap_or(false);
        Self(prev)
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
    fn s(&self, v: i32) -> i32 {
        scale_dpi(v, self.dpi)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn ctrl(
        &self,
        font: HFONT,
        class: &str,
        text: &str,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        id: i32,
    ) -> HWND {
        unsafe {
            create_child_control(
                self.parent,
                self.inst,
                font,
                class,
                text,
                WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
                self.s(x),
                self.s(y),
                self.s(w),
                self.s(h),
                id as isize,
            )
        }
    }

    unsafe fn header(&self, text: &str, x: i32, y: i32, w: i32) -> HWND {
        unsafe {
            self.ctrl(
                self.bold,
                "STATIC",
                text,
                SS_NOPREFIX_VAL | SS_CENTERIMAGE_VAL,
                x,
                y,
                w,
                18,
                0,
            )
        }
    }

    unsafe fn label(&self, text: &str, x: i32, y: i32, w: i32, h: i32, single: bool) -> HWND {
        let flags = if single {
            SS_NOPREFIX_VAL | SS_CENTERIMAGE_VAL
        } else {
            SS_NOPREFIX_VAL
        };
        unsafe { self.ctrl(self.body, "STATIC", text, flags, x, y, w, h, 0) }
    }

    unsafe fn edit(&self, x: i32, y: i32, w: i32, id: i32, extra: u32) -> HWND {
        let style = WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_RIGHT_VAL | extra;
        unsafe { self.ctrl(self.body, "EDIT", "", style, x, y, w, 20, id) }
    }

    unsafe fn checkbox(&self, text: &str, x: i32, y: i32, w: i32, id: i32) -> HWND {
        let style = WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32;
        unsafe { self.ctrl(self.body, "BUTTON", text, style, x, y, w, 20, id) }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn button(
        &self,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        id: i32,
        def: bool,
    ) -> HWND {
        let kind = if def {
            BS_DEFPUSHBUTTON as u32
        } else {
            BS_PUSHBUTTON as u32
        };
        unsafe {
            self.ctrl(
                self.body,
                "BUTTON",
                text,
                WS_TABSTOP.0 | kind,
                x,
                y,
                w,
                h,
                id,
            )
        }
    }
}

/// 在滚动子视口内构建左/中/右三栏控件，并在主窗口底部构建固定底栏控件。
pub(super) unsafe fn build_controls(
    host: HWND,
    pane: HWND,
    inst: HINSTANCE,
    body: HFONT,
    bold: HFONT,
    dpi: i32,
) -> CtrlSet {
    let b = Builder {
        parent: pane,
        inst,
        body,
        bold,
        dpi,
    };
    let footer = Builder {
        parent: host,
        inst,
        body,
        bold,
        dpi,
    };
    let mut c = CtrlSet {
        scroll_pane: pane,
        ..CtrlSet::default()
    };
    unsafe {
        // 左栏：Needs / Personality / 体重与情绪覆写 / 位置与连跳
        let lx = 12;
        b.header("基础数值 (0-100)", lx, 10, 268);
        for (i, label) in DIRECT_LABELS.iter().enumerate().take(7) {
            let y = 32 + i as i32 * 23;
            b.label(label, lx, y, 86, 20, true);
            c.direct_edits[i] = b.edit(lx + 90, y, 72, ID_DIRECT_EDIT_BASE + i as i32, 0);
        }
        c.personality_hdr = b.header("性格 (0-100)", lx, 201, 268);
        for i in 0..4 {
            let idx = 7 + i;
            let y = 223 + i as i32 * 23;
            b.label(DIRECT_LABELS[idx], lx, y, 86, 20, true);
            c.direct_edits[idx] = b.edit(lx + 90, y, 72, ID_DIRECT_EDIT_BASE + idx as i32, 0);
        }
        b.header("计算值（勾选=临时覆写）", lx, 323, 268);
        for (i, label) in OVERRIDE_LABELS.iter().enumerate().take(2) {
            let y = 345 + i as i32 * 24;
            c.ov_checks[i] = b.checkbox(label, lx, y, 92, ID_OV_CHK_BASE + i as i32);
            c.ov_edits[i] = b.edit(lx + 94, y, 66, ID_OV_EDIT_BASE + i as i32, WS_DISABLED.0);
            c.ov_hints[i] = b.label("", lx + 166, y, 114, 20, true);
        }
        b.header("位置与连跳", lx, 403, 268);
        let pos_hints = ["物理 px", "物理 px", "默认 4（1-6）"];
        for (i, hint) in pos_hints.iter().enumerate() {
            let idx = 11 + i;
            let y = 425 + i as i32 * 24;
            let extra = if i == 2 { ES_NUMBER as u32 } else { 0 };
            b.label(DIRECT_LABELS[idx], lx, y, 86, 20, true);
            c.direct_edits[idx] = b.edit(lx + 90, y, 72, ID_DIRECT_EDIT_BASE + idx as i32, extra);
            b.label(hint, lx + 168, y, 112, 20, true);
        }

        // 中栏：跳跃包络 / 自主动作权重与门控
        let mx = 292;
        b.header("跳跃包络（逻辑 px）", mx, 10, 308);
        c.fix_env = b.checkbox(
            "开发期固定包络（关=按体重/肌肉算）",
            mx,
            32,
            308,
            ID_FIX_ENV,
        );
        for i in 0..6 {
            let oi = 2 + i;
            let y = 58 + i as i32 * 24;
            c.ov_checks[oi] =
                b.checkbox(OVERRIDE_LABELS[oi], mx, y, 112, ID_OV_CHK_BASE + oi as i32);
            c.ov_edits[oi] = b.edit(mx + 114, y, 64, ID_OV_EDIT_BASE + oi as i32, WS_DISABLED.0);
            c.ov_hints[oi] = b.label("", mx + 184, y, 124, 20, true);
        }
        b.header("自主动作权重（门控 vs 权重）", mx, 216, 308);
        c.fix_weights = b.checkbox(
            "开发期固定权重（关=按性格/状态算）",
            mx,
            238,
            308,
            ID_FIX_WEIGHTS,
        );
        for i in 0..5 {
            let oi = 8 + i;
            let y = 264 + i as i32 * 24;
            c.ov_checks[oi] =
                b.checkbox(OVERRIDE_LABELS[oi], mx, y, 78, ID_OV_CHK_BASE + oi as i32);
            c.ov_edits[oi] = b.edit(mx + 80, y, 58, ID_OV_EDIT_BASE + oi as i32, WS_DISABLED.0);
            c.ov_hints[oi] = b.label("", mx + 144, y, 164, 20, true);
        }
        b.header("调试开关（写入设置，默认开启）", mx, 390, 308);
        c.set_terrain = b.checkbox("窗顶地形", mx, 412, 148, ID_SET_TERRAIN);
        c.set_gaze = b.checkbox("眼神配合动作", mx + 156, 412, 152, ID_SET_GAZE);
        b.header("穿窗实验（仅内存，待移除）", mx, 440, 308);
        b.label("遇高窗穿行", mx, 462, 86, 22, true);
        c.pass_mode = b.ctrl(
            body,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            mx + 90,
            461,
            160,
            140,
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
        c.pass_no_exit = b.checkbox("无出口允许钻入（窗后停驻）", mx, 488, 308, ID_PASS_NO_EXIT);
        set_check_if_changed(c.pass_no_exit, DEFAULT_ALLOW_PASS_WITHOUT_EXIT);
        let _ = EnableWindow(
            c.pass_no_exit,
            WindowPassMode::default().behind_style().is_some(),
        );
        let legend = "说明：\r\n• 勾选数值复选框即启用临时覆写（仅内存），取消回归计算值。\r\n• 自主动作先过门控（冷却/等待/疲劳/免打扰/稳定窗），再按权重抽样。\r\n• 遇高窗穿行仅作用于跳不上的高窗，默认窗后阴影；开启无出口允许钻入后，移开窗口即可揪出小猫。\r\n• 回车或点「应用」生效，Esc 隐藏窗口，可上下滚动或拖边调高。";
        b.label(legend, mx, 514, 308, 108, false);

        // 右栏：17 项动作直触 + 遥测
        let rx = 612;
        b.header("动作直触列表", rx, 10, 244);
        for (i, (label, _)) in TRIGGERS.iter().enumerate() {
            let col = (i % 3) as i32;
            let row = (i / 3) as i32;
            let _ = b.button(
                label,
                rx + col * 83,
                32 + row * 30,
                78,
                26,
                ID_TRIGGER_BASE + i as i32,
                false,
            );
        }
        b.header("地形与运行遥测", rx, 214, 244);
        c.telemetry = b.label("", rx, 234, 244, 356, false);

        // 固定日志区与底栏（直接挂在主窗口，位置由 scroll 模块在 WM_SIZE 维护）
        c.log_hdr = footer.header("运行与动作日志", 12, 518, 220);
        c.btn_log_clear = footer.button("清空日志", 714, 514, 68, 22, ID_LOG_CLEAR, false);
        c.btn_log_copy = footer.button("复制日志", 788, 514, 68, 22, ID_LOG_COPY, false);
        let log_style =
            WS_BORDER.0 | WS_VSCROLL.0 | ES_MULTILINE_VAL | ES_AUTOVSCROLL_VAL | ES_READONLY_VAL;
        c.log_edit = footer.ctrl(
            footer.body,
            "EDIT",
            "",
            log_style,
            12,
            540,
            844,
            88,
            ID_LOG_EDIT,
        );
        c.feedback = footer.label(
            "就绪：修改后按 Enter 或点「应用」。",
            12,
            642,
            616,
            20,
            true,
        );
        c.btn_clear = footer.button("清除临时覆写", 640, 638, 112, 28, ID_CLEAR, false);
        c.btn_apply = footer.button("应用", 762, 638, 94, 28, ID_APPLY, true);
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
            let _ = EnableWindow(edit, field.overridden);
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
    let age_text = whisker_core::stats::format_age(s.age_months);
    let [aj, af, aa] = s.affect;
    format!(
        "实例：{id}（{breed} · {age_text}）\r\n情绪：{al} J{aj:.2} F{af:.2} A{aa:.2}\r\n行为：{beh}（{mode}）\r\nFPS：{fps:.1}  缩放：{sc:.2}x\r\n脚底：({fx}, {fy})\r\n支撑：{sup} (y={sy})\r\n窗台数：{wp}\r\n顶空下界：min_y={my}\r\n最高可达：{highest}\r\n最近不可达：{nearest}\r\n地形：{wt}  免打扰：{dnd}\r\n眼神：{gm}\r\n在场：{pres}  工作：{wm}m\r\n前景：{focus}\r\n捂眼：{cov}  同伴：{peers}\r\n内存：{mem}",
        id = s.id,
        breed = s.breed_label,
        al = s.affect_label,
        beh = s.behavior,
        mode = s.mode,
        fps = s.fps,
        sc = s.scale,
        fx = s.foot.0,
        fy = s.foot.1,
        sup = s.support_label,
        sy = s.support_y,
        wp = s.window_platforms,
        my = s.min_jump_y,
        wt = on_off(s.window_terrain),
        dnd = on_off(s.do_not_disturb),
        gm = s.gaze_mode,
        pres = s.presence,
        wm = s.work_minutes,
        cov = s.cover_phase,
        peers = s.peers,
    )
}

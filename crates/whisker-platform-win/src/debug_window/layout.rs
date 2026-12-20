//! 调试窗口的三栏 DPI 缩放控件构建与受 `SYNCING` 保护的只读快照同步。
//! 子模块导航：控件构建器 `builder`、快照同步与遥测格式化 `sync`。

use whisker_core::behavior::{DEFAULT_ALLOW_PASS_WITHOUT_EXIT, WindowPassMode};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CBS_DROPDOWNLIST, ES_NUMBER, SendMessageW, WS_DISABLED, WS_TABSTOP, WS_VSCROLL,
};

use crate::{
    to_wide,
    ui::{SurfaceRole, UiFonts, theme},
};

use super::{
    CB_ADDSTRING_MSG, CB_SETCURSEL_MSG, CtrlSet, DIRECT_LABELS, ID_APPLY, ID_CLEAR,
    ID_DIRECT_EDIT_BASE, ID_FEEDBACK, ID_FIX_ENV, ID_FIX_WEIGHTS, ID_HINT, ID_LEGEND, ID_LOG_CLEAR,
    ID_LOG_COPY, ID_LOG_EDIT, ID_LOG_HDR, ID_OV_CHK_BASE, ID_OV_EDIT_BASE, ID_PASS_MODE,
    ID_PASS_NO_EXIT, ID_SET_GAZE, ID_SET_TERRAIN, ID_TRIGGER_BASE, OVERRIDE_LABELS, POMO_BTN_H,
    POMO_BTN_Y, POMO_BTNS, TRIGGERS,
    paint::{LRect, LX, MX, RX, direct_edit_rect, override_edit_rect, trigger_rect},
};

mod builder;
mod sync;
use builder::{Builder, ES_AUTOVSCROLL_VAL, ES_MULTILINE_VAL, ES_READONLY_VAL};
use sync::set_check_if_changed;
pub(in crate::debug_window) use sync::{
    scroll_edit_to_end, set_text_guarded, set_text_if_changed, sync_controls,
};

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
        // 道具演出卡片（Card 11）与隐藏实验卡片（Card 12）
        b.header("道具演出（3×3 矩阵）", LX, 556, 262, 0);
        b.label(
            "道具切换与位置复位均经由运行时统一回调派发",
            lr(LX, 676, 262, 36),
            false,
            ID_HINT,
        );
        b.header("隐藏实验与回顾（4×2 矩阵）", MX, 556, 302, 0);
        let legend = "说明：勾选数值即启用临时覆写（仅内存）；回车/点「应用」生效，Esc 隐藏。\r\n高窗穿行默认窗后阴影；隐藏实验项仅在此面板触发，不污染右键主菜单。";
        b.label(legend, lr(MX, 646, 302, 72), false, ID_LEGEND);

        // 右栏：地形位移与动作直触 + 全部 37 项矩阵按钮
        b.header("地形位移与动作直触", RX, 18, 242, 0);
        for (i, (label, _)) in TRIGGERS.iter().enumerate() {
            let _ = b.button(
                label,
                trigger_rect(i),
                ID_TRIGGER_BASE + i as i32,
                ButtonKind::Secondary,
                SurfaceRole::Card,
            );
        }
        b.header("陪伴状态（番茄钟 / 记忆）", RX, 234, 242, 0);
        c.pomodoro_lbl = b.label("番茄钟：空闲", lr(RX, 256, 242, 18), true, 0);
        c.memory_lbl = b.label("记忆：共 0 条", lr(RX, 276, 242, 18), true, 0);
        for (label, x, w, id, _) in &POMO_BTNS {
            let (label, x, w, id) = (*label, *x, *w, *id);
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

        // 底部全宽卡片：常用 CLI 快捷入口
        super::cli_bar::build_cli_bar(pane, inst, fonts, dpi, &mut c);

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

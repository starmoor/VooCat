//! 调试窗口的网格化 DPI 缩放控件构建与受 `SYNCING` 保护的只读快照同步。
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
    ID_PASS_NO_EXIT, ID_SET_GAZE, ID_SET_TERRAIN, ID_SIDEBAR_BACKDROP, ID_TRIGGER_BASE,
    OVERRIDE_LABELS, POMO_BTNS, TRIGGERS,
    paint::{
        CARD_BASE, CARD_COMPUTED, CARD_ENVELOPE, CARD_EXPERIMENTS, CARD_PERSONALITY, CARD_POS,
        CARD_PROPS, CARD_SWITCHES, CARD_TELEMETRY, CARD_TERRAIN_ACTS, CARD_WEIGHTS, LEFT_HINT_W,
        LEFT_HINT_X, LEFT_INNER_W, LEFT_INNER_X, LEFT_LABEL_W, LRect, PANE_CARDS, RIGHT_INNER_W,
        RIGHT_INNER_X, TOP_COL_W, TOP_LEFT_X, TOP_RIGHT_X, direct_edit_rect, override_edit_rect,
        pomo_btn_rect, trigger_rect,
    },
};

mod builder;
mod sync;
use builder::{Builder, ES_AUTOVSCROLL_VAL, ES_MULTILINE_VAL, ES_READONLY_VAL};
use sync::set_check_if_changed;
pub(in crate::debug_window) use sync::{
    scroll_edit_to_end, set_text_guarded, set_text_if_changed, sync_controls,
};

/// 在滚动子视口内构建顶部双列遥测、左栏状态检查器、右栏动作总控台与底部 CLI 栏，并在主窗口底部构建固定底栏控件。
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
    let card_y = |idx: usize| PANE_CARDS[idx].rect.y as i32;
    unsafe {
        // 顶部通栏（Card 0）：双列等宽遥测与陪伴状态
        let top_y = card_y(CARD_TELEMETRY);
        b.header(
            "核心状态、地形与陪伴遥测",
            TOP_LEFT_X,
            top_y + 10,
            TOP_COL_W,
            0,
        );
        c.telemetry_left = b.label("", lr(TOP_LEFT_X, top_y + 34, TOP_COL_W, 104), false, 0);
        c.pomodoro_lbl = b.label(
            "番茄钟：空闲",
            lr(TOP_LEFT_X, top_y + 150, TOP_COL_W, 18),
            true,
            0,
        );
        c.memory_lbl = b.label(
            "记忆：共 0 条",
            lr(TOP_LEFT_X, top_y + 172, TOP_COL_W, 18),
            true,
            0,
        );
        for (i, &(label, id, _)) in POMO_BTNS.iter().enumerate() {
            let _ = b.button(
                label,
                pomo_btn_rect(i),
                id,
                ButtonKind::Secondary,
                SurfaceRole::Card,
            );
        }
        b.header(
            "互动意愿、环境门控与实时天气",
            TOP_RIGHT_X,
            top_y + 10,
            TOP_COL_W,
            0,
        );
        c.telemetry_right = b.label("", lr(TOP_RIGHT_X, top_y + 34, TOP_COL_W, 190), false, 0);

        // 左半区（Card 1..=6）：状态与覆写检查器（统一垂直对齐轴）
        b.header(
            "基础数值 (0-100)",
            LEFT_INNER_X,
            card_y(CARD_BASE) + 10,
            LEFT_INNER_W,
            0,
        );
        for (i, label) in DIRECT_LABELS.iter().enumerate().take(7) {
            let fr = direct_edit_rect(i);
            b.label(label, lr(LEFT_INNER_X, fr.y + 1, LEFT_LABEL_W, 18), true, 0);
            c.direct_edits[i] = b.edit(fr, ID_DIRECT_EDIT_BASE + i as i32, 0);
        }
        c.personality_hdr = b.header(
            "性格 (0-100)",
            LEFT_INNER_X,
            card_y(CARD_PERSONALITY) + 10,
            LEFT_INNER_W,
            0,
        );
        for i in 0..4 {
            let idx = 7 + i;
            let fr = direct_edit_rect(idx);
            b.label(
                DIRECT_LABELS[idx],
                lr(LEFT_INNER_X, fr.y + 1, LEFT_LABEL_W, 18),
                true,
                0,
            );
            c.direct_edits[idx] = b.edit(fr, ID_DIRECT_EDIT_BASE + idx as i32, 0);
        }
        b.header(
            "计算值（勾选=临时覆写）",
            LEFT_INNER_X,
            card_y(CARD_COMPUTED) + 10,
            LEFT_INNER_W,
            0,
        );
        for (i, label) in OVERRIDE_LABELS.iter().enumerate().take(2) {
            let fr = override_edit_rect(i);
            c.ov_checks[i] = b.checkbox(
                label,
                LEFT_INNER_X,
                fr.y,
                LEFT_LABEL_W,
                ID_OV_CHK_BASE + i as i32,
            );
            c.ov_edits[i] = b.edit(fr, ID_OV_EDIT_BASE + i as i32, WS_DISABLED.0);
            c.ov_hints[i] = b.label(
                "",
                lr(LEFT_HINT_X, fr.y + 1, LEFT_HINT_W, 18),
                true,
                ID_HINT,
            );
        }
        b.header(
            "位置与连跳",
            LEFT_INNER_X,
            card_y(CARD_POS) + 10,
            LEFT_INNER_W,
            0,
        );
        for (i, hint) in ["物理 px", "物理 px", "默认 4（1-6）"].iter().enumerate() {
            let idx = 11 + i;
            let fr = direct_edit_rect(idx);
            let extra = if i == 2 { ES_NUMBER as u32 } else { 0 };
            b.label(
                DIRECT_LABELS[idx],
                lr(LEFT_INNER_X, fr.y + 1, LEFT_LABEL_W, 18),
                true,
                0,
            );
            c.direct_edits[idx] = b.edit(fr, ID_DIRECT_EDIT_BASE + idx as i32, extra);
            b.label(
                hint,
                lr(LEFT_HINT_X, fr.y + 1, LEFT_HINT_W, 18),
                true,
                ID_HINT,
            );
        }
        let env_y = card_y(CARD_ENVELOPE);
        b.header(
            "跳跃包络（逻辑 px）",
            LEFT_INNER_X,
            env_y + 10,
            LEFT_INNER_W,
            0,
        );
        c.fix_env = b.checkbox(
            "开发期固定包络（关=按体重/肌肉算）",
            LEFT_INNER_X,
            env_y + 32,
            LEFT_INNER_W,
            ID_FIX_ENV,
        );
        for i in 0..6 {
            let oi = 2 + i;
            let fr = override_edit_rect(oi);
            c.ov_checks[oi] = b.checkbox(
                OVERRIDE_LABELS[oi],
                LEFT_INNER_X,
                fr.y,
                LEFT_LABEL_W,
                ID_OV_CHK_BASE + oi as i32,
            );
            c.ov_edits[oi] = b.edit(fr, ID_OV_EDIT_BASE + oi as i32, WS_DISABLED.0);
            c.ov_hints[oi] = b.label(
                "",
                lr(LEFT_HINT_X, fr.y + 1, LEFT_HINT_W, 18),
                true,
                ID_HINT,
            );
        }
        let wt_y = card_y(CARD_WEIGHTS);
        b.header(
            "自主动作权重（门控 vs 权重）",
            LEFT_INNER_X,
            wt_y + 10,
            LEFT_INNER_W,
            0,
        );
        c.fix_weights = b.checkbox(
            "开发期固定权重（关=按性格/状态算）",
            LEFT_INNER_X,
            wt_y + 32,
            LEFT_INNER_W,
            ID_FIX_WEIGHTS,
        );
        for i in 0..5 {
            let oi = 8 + i;
            let fr = override_edit_rect(oi);
            c.ov_checks[oi] = b.checkbox(
                OVERRIDE_LABELS[oi],
                LEFT_INNER_X,
                fr.y,
                LEFT_LABEL_W,
                ID_OV_CHK_BASE + oi as i32,
            );
            c.ov_edits[oi] = b.edit(fr, ID_OV_EDIT_BASE + oi as i32, WS_DISABLED.0);
            c.ov_hints[oi] = b.label(
                "",
                lr(LEFT_HINT_X, fr.y + 1, LEFT_HINT_W, 18),
                true,
                ID_HINT,
            );
        }

        // 右半区（Card 7..=10）：交互动作总控台（四块对称齐平）
        b.header(
            "地形位移与动作直触（4×5 矩阵）",
            RIGHT_INNER_X,
            card_y(CARD_TERRAIN_ACTS) + 10,
            RIGHT_INNER_W,
            0,
        );
        let props_y = card_y(CARD_PROPS);
        b.header(
            "道具演出（3×3 矩阵）",
            RIGHT_INNER_X,
            props_y + 10,
            RIGHT_INNER_W,
            0,
        );
        b.label(
            "道具切换与位置复位均经由运行时统一回调派发",
            lr(RIGHT_INNER_X, props_y + 148, RIGHT_INNER_W, 20),
            true,
            ID_HINT,
        );
        let exp_y = card_y(CARD_EXPERIMENTS);
        b.header(
            "隐藏实验与回顾（4×2 矩阵）",
            RIGHT_INNER_X,
            exp_y + 10,
            RIGHT_INNER_W,
            0,
        );
        b.label(
            "隐藏实验项仅在此面板触发，不污染右键主菜单。",
            lr(RIGHT_INNER_X, exp_y + 110, RIGHT_INNER_W, 20),
            true,
            ID_HINT,
        );
        for (i, (label, _)) in TRIGGERS.iter().enumerate() {
            let _ = b.button(
                label,
                trigger_rect(i),
                ID_TRIGGER_BASE + i as i32,
                ButtonKind::Secondary,
                SurfaceRole::Card,
            );
        }
        let sw_y = card_y(CARD_SWITCHES);
        b.header(
            "调试开关（写入设置，默认开启）",
            RIGHT_INNER_X,
            sw_y + 10,
            RIGHT_INNER_W,
            0,
        );
        c.set_terrain = b.checkbox("窗顶地形", RIGHT_INNER_X, sw_y + 36, 200, ID_SET_TERRAIN);
        c.set_gaze = b.checkbox(
            "眼神配合动作",
            RIGHT_INNER_X + 214,
            sw_y + 36,
            200,
            ID_SET_GAZE,
        );
        b.header(
            "穿窗实验（仅内存，待移除）",
            RIGHT_INNER_X,
            sw_y + 77,
            RIGHT_INNER_W,
            0,
        );
        b.label("遇高窗穿行", lr(RIGHT_INNER_X, sw_y + 103, 88, 20), true, 0);
        c.pass_mode = b.ctrl(
            b.body,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            lr(RIGHT_INNER_X + 94, sw_y + 102, 196, 140),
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
        c.pass_no_exit = b.checkbox(
            "无出口允许钻入（窗后停驻）",
            RIGHT_INNER_X,
            sw_y + 132,
            RIGHT_INNER_W,
            ID_PASS_NO_EXIT,
        );
        set_check_if_changed(c.pass_no_exit, DEFAULT_ALLOW_PASS_WITHOUT_EXIT);
        let _ = EnableWindow(
            c.pass_no_exit,
            WindowPassMode::default().behind_style().is_some(),
        );
        b.label(
            "设置边栏材质",
            lr(RIGHT_INNER_X, sw_y + 163, 88, 20),
            true,
            0,
        );
        c.sidebar_backdrop = b.ctrl(
            b.body,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            lr(RIGHT_INNER_X + 94, sw_y + 161, 196, 120),
            ID_SIDEBAR_BACKDROP,
        );
        for mode in theme::SidebarBackdropMode::ALL {
            let wide = to_wide(mode.label());
            SendMessageW(
                c.sidebar_backdrop,
                CB_ADDSTRING_MSG,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
        SendMessageW(
            c.sidebar_backdrop,
            CB_SETCURSEL_MSG,
            Some(WPARAM(theme::sidebar_backdrop_mode().index())),
            Some(LPARAM(0)),
        );
        let legend = "操作说明：\r\n• 勾选数值即启用临时覆写（仅内存），底部可一键清除。\r\n• 按 Enter 或点「应用」立即生效，按 Esc 隐藏窗口。\r\n• 高窗穿行默认使用窗后阴影；穿窗设置仅保留于当前会话。";
        b.label(
            legend,
            lr(RIGHT_INNER_X, sw_y + 198, RIGHT_INNER_W, 164),
            false,
            ID_LEGEND,
        );

        // 底部全宽卡片（Card 11）：常用 CLI 快捷入口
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

//! 原生 Win32 设置面板的控件布局填充与界面字体创建。

use super::*;

pub(super) unsafe fn populate_controls(
    hwnd: HWND,
    inst: HINSTANCE,
    font: HFONT,
    view: &SettingsView,
) {
    let label = |text: &str, x: i32, y: i32, w: i32, h: i32| unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "STATIC",
            text,
            WS_CHILD | WS_VISIBLE,
            x,
            y,
            w,
            h,
            0,
        );
    };
    let edit = |text: &str, x: i32, y: i32, w: i32, h: i32, id: i32, extra: u32| unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "EDIT",
            text,
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | WINDOW_STYLE(extra),
            x,
            y,
            w,
            h,
            id,
        );
    };
    let button = |text: &str, x: i32, y: i32, w: i32, h: i32, id: i32, style: u32| unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "BUTTON",
            text,
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style),
            x,
            y,
            w,
            h,
            id,
        )
    };

    // 1. 大模型设置
    label("大模型设置", 16, 12, 120, 20);
    let chk_llm = button(
        "启用大模型",
        16,
        36,
        110,
        22,
        ID_LLM_ENABLED,
        BS_AUTOCHECKBOX as u32,
    );
    if view.llm_enabled {
        unsafe {
            SendMessageW(
                chk_llm,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }
    label("服务商", 140, 38, 52, 20);
    let combo = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "COMBOBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            195,
            34,
            110,
            100,
            ID_LLM_PROVIDER,
        )
    };
    for name in ["glm", "deepseek"] {
        let w = to_wide(name);
        unsafe {
            SendMessageW(
                combo,
                CB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    let prov_idx = if view.llm_provider.eq_ignore_ascii_case("deepseek") {
        1
    } else {
        0
    };
    unsafe {
        SendMessageW(combo, CB_SETCURSEL_MSG, Some(WPARAM(prov_idx)), None);
    }

    label("模型", 320, 38, 40, 20);
    edit(
        &view.llm_model,
        362,
        35,
        130,
        22,
        ID_LLM_MODEL,
        ES_AUTOHSCROLL as u32,
    );
    label("接口地址", 16, 68, 64, 20);
    edit(
        &view.llm_base_url,
        84,
        65,
        408,
        22,
        ID_LLM_BASE_URL,
        ES_AUTOHSCROLL as u32,
    );
    let key_label = if view.llm_has_key {
        "新密钥（留空保留原密钥）"
    } else {
        "API 密钥"
    };
    label(key_label, 16, 98, 160, 20);
    edit(
        "",
        180,
        95,
        312,
        22,
        ID_LLM_KEY,
        (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
    );

    // 2. 音量与开机自启
    label("音量 (0-100)", 16, 136, 90, 20);
    edit(
        &view.volume.to_string(),
        108,
        133,
        64,
        22,
        ID_VOLUME,
        ES_NUMBER as u32,
    );
    let chk_mute = button("静音", 188, 135, 72, 22, ID_MUTED, BS_AUTOCHECKBOX as u32);
    if view.muted {
        unsafe {
            SendMessageW(
                chk_mute,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }
    let chk_auto = button(
        "开机自动启动",
        280,
        135,
        140,
        22,
        ID_AUTOSTART,
        BS_AUTOCHECKBOX as u32,
    );
    if view.autostart {
        unsafe {
            SendMessageW(
                chk_auto,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }

    label("自主散步", 16, 169, 64, 20);
    let wander_combo = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "COMBOBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            84,
            165,
            140,
            120,
            ID_WANDER,
        )
    };
    for mode in [
        WanderFrequency::Off,
        WanderFrequency::Rare,
        WanderFrequency::Normal,
    ] {
        let w = to_wide(mode.label());
        unsafe {
            SendMessageW(
                wander_combo,
                CB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    let wander_idx = match view.wander {
        WanderFrequency::Off => 0,
        WanderFrequency::Rare => 1,
        WanderFrequency::Normal => 2,
    };
    unsafe {
        SendMessageW(
            wander_combo,
            CB_SETCURSEL_MSG,
            Some(WPARAM(wander_idx)),
            None,
        );
    }
    let chk_dnd = button("免打扰", 240, 168, 76, 22, ID_DND, BS_AUTOCHECKBOX as u32);
    if view.do_not_disturb {
        unsafe {
            SendMessageW(
                chk_dnd,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }
    let chk_gaze = button(
        "眼神配合动作(调试)",
        324,
        168,
        168,
        22,
        ID_GAZE_ACTION,
        BS_AUTOCHECKBOX as u32,
    );
    if view.gaze_mode == GazeMode::Action {
        unsafe {
            SendMessageW(
                chk_gaze,
                BM_SETCHECK_MSG,
                Some(WPARAM(BST_CHECKED_VAL)),
                None,
            );
        }
    }

    // 3. 定时提醒
    label("定时提醒", 16, 204, 120, 20);
    let rem_list = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "LISTBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
            16,
            227,
            396,
            100,
            ID_REM_LIST,
        )
    };
    for rem in &view.reminders {
        let line = match &rem.window {
            Some(win) => format!("{}  每 {} 分钟  ({})", rem.text, rem.every_minutes, win),
            None => format!("{}  每 {} 分钟", rem.text, rem.every_minutes),
        };
        let w = to_wide(&line);
        unsafe {
            SendMessageW(
                rem_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    button(
        "删除选中",
        420,
        227,
        72,
        26,
        ID_REM_DEL,
        BS_PUSHBUTTON as u32,
    );
    label("新提醒", 16, 336, 48, 20);
    edit("", 66, 333, 175, 22, ID_REM_TEXT, ES_AUTOHSCROLL as u32);
    label("分钟", 246, 336, 34, 20);
    edit("45", 282, 333, 44, 22, ID_REM_EVERY, ES_NUMBER as u32);
    edit("", 332, 333, 80, 22, ID_REM_WINDOW, ES_AUTOHSCROLL as u32);
    button("添加", 420, 332, 72, 24, ID_REM_ADD, BS_PUSHBUTTON as u32);

    // 4. 实例管理
    label("实例管理", 16, 372, 120, 20);
    let inst_list = unsafe {
        add_control(
            hwnd,
            inst,
            font,
            "LISTBOX",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
            16,
            395,
            396,
            100,
            ID_INST_LIST,
        )
    };
    for item in &view.instances {
        let state = if item.is_self {
            "当前运行中"
        } else if item.running {
            "运行中"
        } else {
            "未运行"
        };
        let line = format!("{}  [{}]", item.id, state);
        let w = to_wide(&line);
        unsafe {
            SendMessageW(
                inst_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
    }
    button(
        "新开一只猫",
        420,
        395,
        78,
        26,
        ID_INST_NEW,
        BS_PUSHBUTTON as u32,
    );
    button(
        "停止选中",
        420,
        429,
        78,
        26,
        ID_INST_STOP,
        BS_PUSHBUTTON as u32,
    );

    // 底部确认/取消
    button("保存", 332, 514, 76, 28, ID_SAVE, BS_DEFPUSHBUTTON as u32);
    button("取消", 418, 514, 76, 28, ID_CANCEL, BS_PUSHBUTTON as u32);
}

pub(super) unsafe fn create_ui_font() -> HFONT {
    unsafe {
        crate::create_font(
            "Segoe UI",
            -14,
            FW_NORMAL.0 as i32,
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
        )
    }
}

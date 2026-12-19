//! 设置面板各分组卡片控件填充与数据目录初始提示文案生成。

use whisker_render::ui::controls::ButtonKind;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

use crate::ui::{SurfaceRole, segmented};

use super::super::*;
use super::{
    Builder, ES_READONLY_VAL, FontHandles, R_BASE_URL, R_DATA_DIR, R_KEY, R_MODEL, R_MODEL_PICK,
    R_POMO_BREAK, R_POMO_FOCUS, R_VOLUME, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br,
};

/// 按当前设置视图生成数据目录行下方的初始提示文案。
fn initial_data_dir_hint(view: &SettingsView) -> String {
    if view.data_dir_overridden {
        "受环境变量 VOOCAT_HOME 覆盖，暂不可更改".to_string()
    } else if !view.data_dir_writable {
        "程序目录不可写，暂不可保存自定义数据目录".to_string()
    } else if let Some(pending) = &view.pending_data_dir {
        format!("新目录已保存，下次重启生效：{pending}")
    } else {
        "修改后下次重启生效；如要保留旧数据请退出后手动复制".to_string()
    }
}

pub(in crate::settings_dialog) unsafe fn populate_controls(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &SettingsView,
) {
    let b = Builder {
        hwnd,
        inst,
        dpi,
        fonts,
    };
    let seg_fonts = (fonts.body, fonts.semibold);
    unsafe {
        // 1. 大模型设置
        b.label(ID_SEC_LLM, "大模型设置", br(22, 10, 120, 18), true);
        b.toggle(
            ID_LLM_ENABLED,
            "启用大模型",
            br(30, 36, 136, 26),
            view.llm_enabled,
        );
        b.label(ID_LBL_PROVIDER, "服务商", br(202, 40, 48, 18), false);
        let prov_idx = super::super::provider_index(&view.llm_provider);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["DeepSeek", "智谱 GLM", "自定义"],
                selected: prov_idx,
                bg: SurfaceRole::Card,
                x: 254,
                y: 36,
                w: 264,
                h: 26,
                id: ID_LLM_PROVIDER,
            },
        );
        b.label(ID_LBL_MODEL, "模型", br(30, 77, 56, 18), false);
        b.edit(
            ID_LLM_MODEL,
            &view.llm_model,
            R_MODEL,
            ES_AUTOHSCROLL as u32,
            super::super::handlers::model_cue_for_provider(prov_idx),
        );
        let pick_btn = b.button(
            ID_LLM_MODEL_PICK,
            "▾",
            R_MODEL_PICK,
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = EnableWindow(pick_btn, false);
        let _ = b.button(
            ID_LLM_MODEL_FETCH,
            "获取",
            br(448, 72, 70, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        b.label_with(
            ID_LLM_MODEL_HINT,
            "",
            br(90, 102, 428, 16),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.label(ID_LBL_BASE_URL, "接口地址", br(30, 133, 56, 18), false);
        b.edit(
            ID_LLM_BASE_URL,
            &view.llm_base_url,
            R_BASE_URL,
            ES_AUTOHSCROLL as u32,
            super::super::handlers::url_cue_for_provider(prov_idx),
        );
        let (key_label, key_cue) = if view.llm_has_key {
            ("新密钥", "留空保留原密钥")
        } else {
            ("API 密钥", "粘贴 API 密钥")
        };
        b.label(ID_LBL_KEY, key_label, br(286, 133, 58, 18), false);
        b.edit(
            ID_LLM_KEY,
            "",
            R_KEY,
            (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            key_cue,
        );

        // 2. 通用与行为
        b.label(ID_SEC_GENERAL, "通用与行为", br(22, 174, 120, 18), true);
        b.label(ID_LBL_VOLUME, "音量 (0-100)", br(30, 209, 82, 18), false);
        b.edit(
            ID_VOLUME,
            &view.volume.to_string(),
            R_VOLUME,
            ES_NUMBER as u32,
            "",
        );
        b.toggle(ID_MUTED, "静音", br(202, 205, 86, 26), view.muted);
        b.toggle(
            ID_AUTOSTART,
            "开机自动启动",
            br(358, 205, 160, 26),
            view.autostart,
        );
        b.label(ID_LBL_WANDER, "自主散步", br(30, 252, 64, 18), false);
        let wander_idx = match view.wander {
            WanderFrequency::Off => 0,
            WanderFrequency::Rare => 1,
            WanderFrequency::Normal => 2,
        };
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &[
                    WanderFrequency::Off.label(),
                    WanderFrequency::Rare.label(),
                    WanderFrequency::Normal.label(),
                ],
                selected: wander_idx,
                bg: SurfaceRole::Card,
                x: 206,
                y: 248,
                w: 312,
                h: 26,
                id: ID_WANDER,
            },
        );
        b.toggle(ID_DND, "免打扰", br(30, 287, 118, 26), view.do_not_disturb);
        b.label(ID_LBL_SHADOW_STYLE, "窗后阴影", br(202, 291, 60, 18), false);
        let shadow_idx = usize::from(
            view.shadow_style == whisker_platform::settings::ShadowStyleSetting::NeutralHalo,
        );
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["经典暗影", "高对比描边"],
                selected: shadow_idx,
                bg: SurfaceRole::Card,
                x: 266,
                y: 287,
                w: 252,
                h: 26,
                id: ID_SHADOW_STYLE,
            },
        );
        b.label(ID_LBL_DATA_DIR, "数据目录", br(30, 329, 60, 18), false);
        b.edit(
            ID_DATA_DIR,
            &view.data_dir,
            R_DATA_DIR,
            ES_AUTOHSCROLL as u32 | ES_READONLY_VAL,
            "",
        );
        let _ = b.button(
            ID_DATA_DIR_OPEN,
            "打开文件夹",
            br(344, 324, 84, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let change_btn = b.button(
            ID_DATA_DIR_CHANGE,
            "更改目录…",
            br(434, 324, 84, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = EnableWindow(
            change_btn,
            !view.data_dir_overridden && view.data_dir_writable,
        );
        let hint = initial_data_dir_hint(view);
        b.label_with(
            ID_DATA_DIR_HINT,
            &hint,
            br(30, 355, 488, 18),
            fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );

        // 3. 定时提醒
        super::super::reminders::populate_reminders_card(&b, view);

        // 4. 实例管理
        super::super::instances::populate_instances_card(&b, view);

        // 5. Mod 管理
        super::super::handlers::populate_mods_card(&b);

        // 6. Token 用量
        super::super::handlers::populate_token_usage_card(&b);

        // 7. 番茄钟
        b.label(ID_SEC_POMODORO, "番茄钟", br(554, 660, 160, 18), true);
        b.label(ID_LBL_POMO_FOCUS, "专注", br(562, 696, 34, 18), false);
        b.edit(
            ID_POMO_FOCUS,
            &view.pomodoro_focus_mins.to_string(),
            R_POMO_FOCUS,
            ES_NUMBER as u32,
            "25",
        );
        b.label(ID_UNIT_POMO_FOCUS, "分钟", br(660, 696, 34, 18), false);
        b.label(ID_LBL_POMO_BREAK, "休息", br(714, 696, 34, 18), false);
        b.edit(
            ID_POMO_BREAK,
            &view.pomodoro_break_mins.to_string(),
            R_POMO_BREAK,
            ES_NUMBER as u32,
            "5",
        );
        b.label(ID_UNIT_POMO_BREAK, "分钟", br(812, 696, 34, 18), false);
        b.label_with(
            ID_POMO_HINT,
            "1–180",
            br(854, 696, 42, 18),
            fonts.caption,
            SS_NOPREFIX_VAL,
        );

        // 底部操作栏
        for (id, label, x, kind) in [
            (ID_CANCEL, "取消", 738, ButtonKind::Secondary),
            (ID_SAVE, "保存", 828, ButtonKind::Primary),
        ] {
            let _ = b.button(id, label, br(x, 750, 80, 28), kind, SurfaceRole::Window);
        }
    }
}

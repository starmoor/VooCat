//! 设置面板的 macOS 15 分组卡片布局、控件创建与 `WM_DPICHANGED` 重排表。

use whisker_render::ui::{
    CardSpec, DividerSpec, InputSpec,
    controls::{ButtonKind, ToggleAlign},
};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

use crate::ui::{
    ChildSpec, SurfaceRole, move_child, segmented, set_child_font, set_cue_banner, spawn_child,
    widgets::{self, WidgetKind},
};

use super::*;

pub(super) const CLIENT_W: i32 = 548;
pub(super) const CLIENT_H: i32 = 754;

const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_ENDELLIPSIS_VAL: u32 = 0x4000;
const ES_READONLY_VAL: u32 = 0x0800;

/// `DialogState` 中字体句柄的轻量借用快照，避免创建控件时持有 `RefCell` 借用。
#[derive(Clone, Copy)]
pub(super) struct FontHandles {
    pub(super) body: HFONT,
    pub(super) semibold: HFONT,
    pub(super) section: HFONT,
    pub(super) caption: HFONT,
}

#[derive(Clone, Copy)]
pub(super) struct BoxRect {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl BoxRect {
    const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    const fn edit_inner(self) -> Self {
        Self::new(self.x + 7, self.y + 5, self.w - 14, self.h - 10)
    }

    const fn list_inner(self) -> Self {
        Self::new(self.x + 4, self.y + 4, self.w - 8, self.h - 8)
    }

    pub(super) const fn to_input(self, focused: bool) -> InputSpec {
        InputSpec::new(
            self.x as f32,
            self.y as f32,
            self.w as f32,
            self.h as f32,
            focused,
            true,
        )
    }
}

pub(super) const CARDS: [CardSpec; 4] = [
    CardSpec::new(16.0, 30.0, 516.0, 134.0),
    CardSpec::new(16.0, 194.0, 516.0, 184.0),
    CardSpec::new(16.0, 408.0, 516.0, 114.0),
    CardSpec::new(16.0, 552.0, 516.0, 144.0),
];

const fn div(x0: f32, x1: f32, y: f32) -> DividerSpec {
    DividerSpec { x0, x1, y }
}

const fn br(x: i32, y: i32, w: i32, h: i32) -> BoxRect {
    BoxRect::new(x, y, w, h)
}

pub(super) const DIVIDERS: [DividerSpec; 6] = [
    div(30.0, 518.0, 74.0),
    div(30.0, 518.0, 118.0),
    div(30.0, 518.0, 240.0),
    div(30.0, 518.0, 282.0),
    div(30.0, 518.0, 318.0),
    div(16.0, 532.0, 706.0),
];

const R_MODEL: BoxRect = br(70, 82, 140, 28);
const R_BASE_URL: BoxRect = br(284, 82, 234, 28);
const R_KEY: BoxRect = br(192, 126, 326, 28);
const R_VOLUME: BoxRect = br(116, 204, 60, 28);
const R_DATA_DIR: BoxRect = br(94, 324, 244, 28);
const R_REM_LIST: BoxRect = br(30, 418, 394, 58);
const R_REM_TEXT: BoxRect = br(30, 484, 204, 28);
const R_REM_EVERY: BoxRect = br(258, 484, 46, 28);
const R_REM_WINDOW: BoxRect = br(328, 484, 96, 28);
const R_INST_LIST: BoxRect = br(30, 562, 394, 88);
const R_CAT_NAME: BoxRect = br(74, 658, 350, 28);

pub(super) const INPUT_FRAMES: [(i32, BoxRect); 11] = [
    (ID_LLM_MODEL, R_MODEL),
    (ID_LLM_BASE_URL, R_BASE_URL),
    (ID_LLM_KEY, R_KEY),
    (ID_VOLUME, R_VOLUME),
    (ID_DATA_DIR, R_DATA_DIR),
    (ID_REM_LIST, R_REM_LIST),
    (ID_REM_TEXT, R_REM_TEXT),
    (ID_REM_EVERY, R_REM_EVERY),
    (ID_REM_WINDOW, R_REM_WINDOW),
    (ID_INST_LIST, R_INST_LIST),
    (ID_CAT_NAME, R_CAT_NAME),
];

#[derive(Clone, Copy)]
enum FontSlot {
    Body,
    Semibold,
    Section,
    Caption,
    Segmented,
}

const LAYOUT_TABLE: &[(i32, BoxRect, FontSlot)] = &[
    (ID_SEC_LLM, br(22, 10, 120, 18), FontSlot::Section),
    (ID_LLM_ENABLED, br(30, 40, 136, 26), FontSlot::Body),
    (ID_LBL_PROVIDER, br(202, 44, 48, 18), FontSlot::Body),
    (ID_LLM_PROVIDER, br(254, 40, 264, 26), FontSlot::Segmented),
    (ID_LBL_MODEL, br(30, 87, 36, 18), FontSlot::Body),
    (ID_LLM_MODEL, R_MODEL.edit_inner(), FontSlot::Body),
    (ID_LBL_BASE_URL, br(224, 87, 56, 18), FontSlot::Body),
    (ID_LLM_BASE_URL, R_BASE_URL.edit_inner(), FontSlot::Body),
    (ID_LBL_KEY, br(30, 131, 158, 18), FontSlot::Body),
    (ID_LLM_KEY, R_KEY.edit_inner(), FontSlot::Body),
    (ID_SEC_GENERAL, br(22, 174, 120, 18), FontSlot::Section),
    (ID_LBL_VOLUME, br(30, 209, 82, 18), FontSlot::Body),
    (ID_VOLUME, R_VOLUME.edit_inner(), FontSlot::Body),
    (ID_MUTED, br(202, 205, 86, 26), FontSlot::Body),
    (ID_AUTOSTART, br(358, 205, 160, 26), FontSlot::Body),
    (ID_LBL_WANDER, br(30, 252, 64, 18), FontSlot::Body),
    (ID_WANDER, br(206, 248, 312, 26), FontSlot::Segmented),
    (ID_DND, br(30, 287, 118, 26), FontSlot::Body),
    (ID_LBL_DATA_DIR, br(30, 329, 60, 18), FontSlot::Body),
    (ID_DATA_DIR, R_DATA_DIR.edit_inner(), FontSlot::Body),
    (ID_DATA_DIR_OPEN, br(344, 324, 84, 28), FontSlot::Body),
    (ID_DATA_DIR_CHANGE, br(434, 324, 84, 28), FontSlot::Body),
    (ID_DATA_DIR_HINT, br(30, 355, 488, 18), FontSlot::Caption),
    (ID_SEC_REM, br(22, 388, 120, 18), FontSlot::Section),
    (ID_REM_LIST, R_REM_LIST.list_inner(), FontSlot::Body),
    (ID_REM_DEL, br(434, 418, 84, 28), FontSlot::Body),
    (ID_REM_TEXT, R_REM_TEXT.edit_inner(), FontSlot::Body),
    (ID_UNIT_EVERY, br(240, 489, 16, 18), FontSlot::Body),
    (ID_REM_EVERY, R_REM_EVERY.edit_inner(), FontSlot::Body),
    (ID_UNIT_MIN, br(308, 489, 16, 18), FontSlot::Body),
    (ID_REM_WINDOW, R_REM_WINDOW.edit_inner(), FontSlot::Body),
    (ID_REM_ADD, br(434, 484, 84, 28), FontSlot::Body),
    (ID_SEC_INST, br(22, 532, 120, 18), FontSlot::Section),
    (ID_INST_LIST, R_INST_LIST.list_inner(), FontSlot::Body),
    (ID_INST_NEW, br(434, 562, 84, 26), FontSlot::Body),
    (ID_INST_STOP, br(434, 593, 84, 26), FontSlot::Body),
    (ID_INST_DEL, br(434, 624, 84, 26), FontSlot::Body),
    (ID_LBL_CAT_NAME, br(30, 663, 40, 18), FontSlot::Body),
    (ID_CAT_NAME, R_CAT_NAME.edit_inner(), FontSlot::Body),
    (ID_INST_RENAME, br(434, 658, 84, 28), FontSlot::Body),
    (ID_CANCEL, br(362, 716, 80, 28), FontSlot::Body),
    (ID_SAVE, br(452, 716, 80, 28), FontSlot::Semibold),
];

/// 按当前设置视图生成数据目录行下方的初始提示文案。
pub(super) fn initial_data_dir_hint(view: &SettingsView) -> String {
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

struct Builder {
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
}

impl Builder {
    unsafe fn label_with(&self, id: i32, text: &str, r: BoxRect, font: HFONT, extra: u32) {
        let spec = ChildSpec {
            class: "STATIC",
            text,
            style: WS_CHILD | WS_VISIBLE | WINDOW_STYLE(extra),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe {
            let _ = spawn_child(self.hwnd, self.inst, font, self.dpi, &spec);
        }
    }

    unsafe fn label(&self, id: i32, text: &str, r: BoxRect, section: bool) {
        let font = if section {
            self.fonts.section
        } else {
            self.fonts.body
        };
        unsafe { self.label_with(id, text, r, font, 0) };
    }

    unsafe fn edit(&self, id: i32, text: &str, frame: BoxRect, extra: u32, cue: &str) {
        let inner = frame.edit_inner();
        let spec = ChildSpec {
            class: "EDIT",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(extra),
            x: inner.x,
            y: inner.y,
            w: inner.w,
            h: inner.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) };
        if !cue.is_empty() {
            unsafe { set_cue_banner(h, cue) };
        }
    }

    unsafe fn toggle(&self, id: i32, text: &str, r: BoxRect, checked: bool) {
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) };
        unsafe {
            widgets::attach_widget(
                h,
                WidgetKind::Toggle {
                    align: ToggleAlign::Right,
                    bg: SurfaceRole::Card,
                },
                checked,
            );
        }
    }

    unsafe fn button(
        &self,
        id: i32,
        text: &str,
        r: BoxRect,
        kind: ButtonKind,
        bg: SurfaceRole,
    ) -> HWND {
        let font = if matches!(kind, ButtonKind::Primary) {
            self.fonts.semibold
        } else {
            self.fonts.body
        };
        let spec = ChildSpec {
            class: "BUTTON",
            text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        let h = unsafe { spawn_child(self.hwnd, self.inst, font, self.dpi, &spec) };
        unsafe { widgets::attach_widget(h, WidgetKind::Push { kind, bg }, false) };
        h
    }

    unsafe fn listbox(&self, id: i32, frame: BoxRect) -> HWND {
        let inner = frame.list_inner();
        let spec = ChildSpec {
            class: "LISTBOX",
            text: "",
            style: WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WS_TABSTOP
                | WINDOW_STYLE((LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32),
            x: inner.x,
            y: inner.y,
            w: inner.w,
            h: inner.h,
            id,
        };
        unsafe { spawn_child(self.hwnd, self.inst, self.fonts.body, self.dpi, &spec) }
    }
}

pub(super) unsafe fn populate_controls(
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
            br(30, 40, 136, 26),
            view.llm_enabled,
        );
        b.label(ID_LBL_PROVIDER, "服务商", br(202, 44, 48, 18), false);
        let prov_idx = super::provider_index(&view.llm_provider);
        let _ = segmented::create_segmented(
            hwnd,
            inst,
            seg_fonts,
            dpi,
            &segmented::SegmentedSpec {
                labels: &["智谱 GLM", "DeepSeek", "自定义"],
                selected: prov_idx,
                bg: SurfaceRole::Card,
                x: 254,
                y: 40,
                w: 264,
                h: 26,
                id: ID_LLM_PROVIDER,
            },
        );
        b.label(ID_LBL_MODEL, "模型", br(30, 87, 36, 18), false);
        b.edit(
            ID_LLM_MODEL,
            &view.llm_model,
            R_MODEL,
            ES_AUTOHSCROLL as u32,
            "",
        );
        b.label(ID_LBL_BASE_URL, "接口地址", br(224, 87, 56, 18), false);
        b.edit(
            ID_LLM_BASE_URL,
            &view.llm_base_url,
            R_BASE_URL,
            ES_AUTOHSCROLL as u32,
            "",
        );
        let (key_label, key_cue) = if view.llm_has_key {
            ("新密钥（留空保留原密钥）", "留空保留原密钥")
        } else {
            ("API 密钥", "粘贴 API 密钥")
        };
        b.label(ID_LBL_KEY, key_label, br(30, 131, 158, 18), false);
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
        b.label(ID_SEC_REM, "定时提醒", br(22, 388, 120, 18), true);
        let rem_list = b.listbox(ID_REM_LIST, R_REM_LIST);
        for rem in &view.reminders {
            let line = match &rem.window {
                Some(win) => format!("{}  每 {} 分钟  ({})", rem.text, rem.every_minutes, win),
                None => format!("{}  每 {} 分钟", rem.text, rem.every_minutes),
            };
            let w = to_wide(&line);
            SendMessageW(
                rem_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
        let _ = b.button(
            ID_REM_DEL,
            "删除选中",
            br(434, 418, 84, 28),
            ButtonKind::Destructive,
            SurfaceRole::Card,
        );
        b.edit(
            ID_REM_TEXT,
            "",
            R_REM_TEXT,
            ES_AUTOHSCROLL as u32,
            "提醒内容，如：喝口水",
        );
        b.label(ID_UNIT_EVERY, "每", br(240, 489, 16, 18), false);
        b.edit(ID_REM_EVERY, "45", R_REM_EVERY, ES_NUMBER as u32, "");
        b.label(ID_UNIT_MIN, "分", br(308, 489, 16, 18), false);
        b.edit(
            ID_REM_WINDOW,
            "",
            R_REM_WINDOW,
            ES_AUTOHSCROLL as u32,
            "09:00-18:00",
        );
        let _ = b.button(
            ID_REM_ADD,
            "添加",
            br(434, 484, 84, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );

        // 4. 实例管理
        b.label(ID_SEC_INST, "实例管理", br(22, 532, 120, 18), true);
        let inst_list = b.listbox(ID_INST_LIST, R_INST_LIST);
        let default_idx = view.instances.iter().position(|it| it.is_self).unwrap_or(0);
        let mut default_name = String::new();
        for (i, item) in view.instances.iter().enumerate() {
            let cat = whisker_platform::settings::instance_cat_name(&item.id);
            if i == default_idx {
                default_name = cat.clone().unwrap_or_default();
            }
            let line = whisker_platform::settings::format_instance_row(
                &item.id,
                cat.as_deref(),
                item.running,
                item.is_self,
            );
            let w = to_wide(&line);
            SendMessageW(
                inst_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
        if !view.instances.is_empty() {
            SendMessageW(inst_list, LB_SETCURSEL_MSG, Some(WPARAM(default_idx)), None);
        }
        for (id, label, y, kind) in [
            (ID_INST_NEW, "新开一只猫", 562, ButtonKind::Secondary),
            (ID_INST_STOP, "停止选中", 593, ButtonKind::Secondary),
            (ID_INST_DEL, "删除实例", 624, ButtonKind::Destructive),
        ] {
            let _ = b.button(id, label, br(434, y, 84, 26), kind, SurfaceRole::Card);
        }
        b.label(ID_LBL_CAT_NAME, "猫名", br(30, 663, 40, 18), false);
        b.edit(
            ID_CAT_NAME,
            &default_name,
            R_CAT_NAME,
            ES_AUTOHSCROLL as u32,
            "选中实例后输入新猫名（最多 8 字）",
        );
        let _ = b.button(
            ID_INST_RENAME,
            "改名",
            br(434, 658, 84, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );

        // 底部操作栏
        for (id, label, x, kind) in [
            (ID_CANCEL, "取消", 362, ButtonKind::Secondary),
            (ID_SAVE, "保存", 452, ButtonKind::Primary),
        ] {
            let _ = b.button(id, label, br(x, 716, 80, 28), kind, SurfaceRole::Window);
        }
    }
}

/// 在 `WM_DPICHANGED` 时按新 DPI 重排全部子控件并切换字体，保留所有已输入内容与选项。
pub(super) unsafe fn apply_layout(hwnd: HWND, dpi: i32, fonts: FontHandles) {
    for &(id, r, slot) in LAYOUT_TABLE {
        let Ok(ctrl) = (unsafe { GetDlgItem(Some(hwnd), id) }) else {
            continue;
        };
        unsafe {
            match slot {
                FontSlot::Body => set_child_font(ctrl, fonts.body),
                FontSlot::Semibold => set_child_font(ctrl, fonts.semibold),
                FontSlot::Section => set_child_font(ctrl, fonts.section),
                FontSlot::Caption => set_child_font(ctrl, fonts.caption),
                FontSlot::Segmented => {
                    segmented::update_style(ctrl, (fonts.body, fonts.semibold), dpi)
                }
            }
            move_child(ctrl, dpi, r.x, r.y, r.w, r.h);
        }
    }
}

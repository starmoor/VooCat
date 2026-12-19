//! 「我的猫咪」显式记忆卡片子模块：纯内存增删编辑器状态与 Win32 记忆卡片控件填充。

use whisker_platform::pet_profile::{PetProfileView, normalize_memory_input};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, ES_AUTOHSCROLL, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, SendMessageW, WINDOW_STYLE,
    WS_CHILD, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::{
    to_wide,
    ui::{
        ChildSpec, SurfaceRole, set_cue_banner, spawn_child,
        widgets::{self, WidgetKind},
    },
};

use super::layout::{
    BoxRect, EM_SETLIMITTEXT, FontHandles, ID_MEM_ADD, ID_MEM_COUNT, ID_MEM_DEL, ID_MEM_INPUT,
    ID_MEM_LIST, ID_SEC_MEMORY, LB_ADDSTRING, R_MEM_ADD, R_MEM_COUNT, R_MEM_DEL, R_MEM_INPUT,
    R_MEM_LIST, R_SEC_MEMORY, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, format_memory_count,
};

/// 显式记忆增删的纯内存编辑器状态，供弹窗回调与离线单测共享。
#[derive(Debug, Clone, Default)]
pub(crate) struct MemoryEditor {
    items: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
}

impl MemoryEditor {
    pub(crate) fn new(initial: &[String]) -> Self {
        Self {
            items: initial.to_vec(),
            added: Vec::new(),
            removed: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, raw: &str) -> Result<String, &'static str> {
        let clean = normalize_memory_input(raw)?;
        if self.items.iter().any(|it| it == &clean) {
            return Err("这条记忆已经在列表里啦");
        }
        self.items.push(clean.clone());
        if let Some(pos) = self.removed.iter().position(|r| r == &clean) {
            self.removed.remove(pos);
        } else {
            self.added.push(clean.clone());
        }
        Ok(clean)
    }

    pub(crate) fn remove_at(&mut self, idx: usize) -> Option<String> {
        if idx >= self.items.len() {
            return None;
        }
        let item = self.items.remove(idx);
        if let Some(pos) = self.added.iter().position(|a| a == &item) {
            self.added.remove(pos);
        } else if !self.removed.iter().any(|r| r == &item) {
            self.removed.push(item.clone());
        }
        Some(item)
    }

    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    pub(crate) fn edits(&self) -> (Vec<String>, Vec<String>) {
        (self.added.clone(), self.removed.clone())
    }
}

/// 创建「猫咪记住的事」卡片内的列表、输入框、增删按钮与计数提示。
pub(super) unsafe fn populate_memory_card(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: FontHandles,
    view: &PetProfileView,
) {
    let make = |class, text: &str, style: u32, r: BoxRect, font, id: i32| unsafe {
        spawn_child(
            hwnd,
            inst,
            font,
            dpi,
            &ChildSpec {
                class,
                text,
                style: WINDOW_STYLE(style),
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                id,
            },
        )
    };
    let st_line = WS_CHILD.0 | WS_VISIBLE.0 | SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL;
    let edit_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;
    let btn_style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32;

    make(
        "STATIC",
        "猫咪记住的事",
        st_line,
        R_SEC_MEMORY,
        fonts.section,
        ID_SEC_MEMORY,
    );
    let list = make(
        "LISTBOX",
        "",
        WS_CHILD.0
            | WS_VISIBLE.0
            | WS_TABSTOP.0
            | WS_VSCROLL.0
            | LBS_NOTIFY as u32
            | LBS_NOINTEGRALHEIGHT as u32,
        R_MEM_LIST.list_inner(),
        fonts.body,
        ID_MEM_LIST,
    );
    for note in &view.memories {
        let wide = to_wide(note);
        unsafe {
            SendMessageW(
                list,
                LB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
    }
    let mem_input = make(
        "EDIT",
        "",
        edit_style,
        R_MEM_INPUT.edit_inner(),
        fonts.body,
        ID_MEM_INPUT,
    );
    unsafe {
        set_cue_banner(mem_input, "记一件关于你的事…");
        SendMessageW(
            mem_input,
            EM_SETLIMITTEXT,
            Some(WPARAM(80)),
            Some(LPARAM(0)),
        );
    }
    let add_btn = make(
        "BUTTON", "记住", btn_style, R_MEM_ADD, fonts.body, ID_MEM_ADD,
    );
    let del_btn = make(
        "BUTTON",
        "忘掉选中",
        btn_style,
        R_MEM_DEL,
        fonts.body,
        ID_MEM_DEL,
    );
    let count_text = format_memory_count(view.memories.len());
    make(
        "STATIC",
        &count_text,
        st_line,
        R_MEM_COUNT,
        fonts.caption,
        ID_MEM_COUNT,
    );
    unsafe {
        widgets::attach_widget(
            add_btn,
            WidgetKind::Push {
                kind: ButtonKind::Secondary,
                bg: SurfaceRole::Card,
            },
            false,
        );
        widgets::attach_widget(
            del_btn,
            WidgetKind::Push {
                kind: ButtonKind::Destructive,
                bg: SurfaceRole::Card,
            },
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_editor_tracks_add_remove_and_undo_cleanly() {
        let mut ed = MemoryEditor::new(&["爱喝乌龙茶".into(), "讨厌香菜".into()]);
        assert_eq!(ed.len(), 2);
        assert!(ed.add("   ").is_err());
        assert!(ed.add("爱喝乌龙茶").is_err());

        // 新增后再立刻删除，不应进入 removed 集合。
        assert_eq!(ed.add("周末去公园").unwrap(), "周末去公园");
        assert_eq!(ed.len(), 3);
        assert_eq!(ed.remove_at(2).as_deref(), Some("周末去公园"));
        assert_eq!(ed.edits(), (vec![], vec![]));

        // 删除既有条目后又重新添加回来，应互相抵消。
        assert_eq!(ed.remove_at(0).as_deref(), Some("爱喝乌龙茶"));
        assert_eq!(ed.edits(), (vec![], vec!["爱喝乌龙茶".to_string()]));
        assert_eq!(ed.add("爱喝乌龙茶").unwrap(), "爱喝乌龙茶");
        assert_eq!(ed.edits(), (vec![], vec![]));

        // 同时包含净新增与净删除。
        assert_eq!(ed.remove_at(0).as_deref(), Some("讨厌香菜"));
        assert_eq!(ed.add("晚上十一点睡觉").unwrap(), "晚上十一点睡觉");
        assert_eq!(
            ed.edits(),
            (
                vec!["晚上十一点睡觉".to_string()],
                vec!["讨厌香菜".to_string()]
            )
        );
    }
}

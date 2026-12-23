//! 自绘弹出菜单字体读取重入安全性与渲染单元测试。

use super::*;
use whisker_render::ui::menu::parse_items;

#[test]
fn with_ui_font_allows_reading_font_state_and_rendering_menu_without_panic() {
    let parsed = parse_items(&["聊一句…", "-", "[x] 静音", "退出"]);
    let style = MenuStyle::default();
    let cur_theme = theme::current();
    let emb_outer = super::super::fonts::menu_embolden();
    let _ = with_ui_font(|font| {
        // 即使回调内再次读取 FONT_MGR 只读访问器也不得触发 RefCell 重入 panic。
        let emb_inner = super::super::fonts::menu_embolden();
        assert_eq!(emb_outer, emb_inner);
        assert!(!super::super::fonts::active_face().is_empty());
        assert!(super::super::fonts::active_weight() >= 300);
        let layout = MenuLayout::compute_with_style(&parsed, font, style);
        let opts = MenuRender {
            hovered: Some(0),
            pressed: None,
            scale: 1.5,
            theme: cur_theme,
            style,
            embolden: emb_inner,
            backdrop: None,
        };
        assert!(render_menu(&parsed, &layout, font, opts).is_some());
    });
}

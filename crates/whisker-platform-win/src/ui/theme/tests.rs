//! 主题表面角色判定与自绘控件圆角边角一致性单元测试。

use super::SurfaceRole;
use whisker_render::ui::{
    CardSpec, SEQUOIA, SEQUOIA_DARK,
    controls::{
        ButtonKind, ControlState, SegmentedState, ToggleAlign, render_button_frame,
        render_checkbox_frame, render_segmented_frame, render_toggle_frame,
    },
};

#[test]
fn surface_role_resolves_card_vs_window_and_matches_control_corners() {
    let cards = [CardSpec::new(16.0, 30.0, 516.0, 134.0)];
    assert_eq!(
        SurfaceRole::for_rect(30.0, 40.0, 136.0, 26.0, &cards),
        SurfaceRole::Card
    );
    assert_eq!(
        SurfaceRole::for_rect(452.0, 750.0, 80.0, 28.0, &cards),
        SurfaceRole::Window
    );
    for t in [&SEQUOIA, &SEQUOIA_DARK] {
        for role in [SurfaceRole::Card, SurfaceRole::Window] {
            let bg = role.color(t);
            for (pw, ph, scale) in [(84u32, 28u32, 1.0f32), (126, 42, 1.5)] {
                for kind in [
                    ButtonKind::Primary,
                    ButtonKind::Secondary,
                    ButtonKind::Destructive,
                ] {
                    let f =
                        render_button_frame(pw, ph, scale, bg, t, kind, ControlState::default())
                            .expect("button frame");
                    assert_eq!(&f.rgba[0..4], &bg);
                    assert_eq!(&f.rgba[((pw - 1) as usize * 4)..][..4], &bg);
                    assert_eq!(&f.rgba[((ph - 1) as usize * pw as usize * 4)..][..4], &bg);
                }
                let tog = render_toggle_frame(
                    pw,
                    ph,
                    scale,
                    bg,
                    t,
                    ToggleAlign::Right,
                    ControlState::default(),
                )
                .expect("toggle frame");
                assert_eq!(&tog.rgba[0..4], &bg);
                let chk = render_checkbox_frame(pw, ph, scale, bg, t, ControlState::default())
                    .expect("checkbox frame");
                assert_eq!(&chk.rgba[0..4], &bg);
                let seg = render_segmented_frame(
                    pw * 2,
                    ph,
                    scale,
                    bg,
                    t,
                    SegmentedState {
                        count: 3,
                        selected: 0,
                        hovered: None,
                        pressed: None,
                        focused: false,
                        disabled: false,
                    },
                )
                .expect("segmented frame");
                assert_eq!(&seg.rgba[0..4], &bg);
                assert_eq!(&seg.rgba[((pw * 2 - 1) as usize * 4)..][..4], &bg);
            }
        }
    }
}

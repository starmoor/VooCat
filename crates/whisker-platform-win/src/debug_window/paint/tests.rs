//! 调试窗口滚动视口卡片几何、网格对齐轴与防重叠/防裁切回归单元测试。

use whisker_render::ui::CardSpec;

use super::grid::{
    CARD_BIO, CARD_CLI, CARD_PAD_X, LEFT_CARD_W, LEFT_CARD_X, LEFT_EDIT_W, LEFT_EDIT_X, OUTER_W,
    OUTER_X, RIGHT_CARD_W, RIGHT_CARD_X,
};
use super::*;
use crate::ui::SurfaceRole;

fn card_rect(c: CardSpec) -> LRect {
    LRect::new(
        c.rect.x as i32,
        c.rect.y as i32,
        c.rect.w as i32,
        c.rect.h as i32,
    )
}

fn overlaps(a: LRect, b: LRect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn inside_card_padded(r: LRect, card: CardSpec, pad_x: i32) -> bool {
    let c = card_rect(card);
    r.x >= c.x + pad_x && r.right() <= c.right() - pad_x && r.y >= c.y && r.bottom() <= c.bottom()
}

#[test]
fn debug_pane_cards_align_to_outer_edges_and_never_overlap() {
    let top = card_rect(PANE_CARDS[CARD_TELEMETRY]);
    let cli = card_rect(PANE_CARDS[CARD_CLI]);
    let bio = card_rect(PANE_CARDS[CARD_BIO]);
    assert_eq!(top.x, OUTER_X);
    assert_eq!(top.w, OUTER_W);
    assert_eq!(cli.x, OUTER_X);
    assert_eq!(cli.w, OUTER_W);
    assert_eq!(bio.x, OUTER_X);
    assert_eq!(bio.w, OUTER_W);
    const { assert!(TOP_COL_W >= 400) };

    let left_cards = &PANE_CARDS[CARD_BASE..=CARD_WEIGHTS];
    let right_cards = &PANE_CARDS[CARD_TERRAIN_ACTS..=CARD_SWITCHES];
    for &c in left_cards {
        let r = card_rect(c);
        assert_eq!(r.x, LEFT_CARD_X, "左栏卡片左缘未对齐");
        assert_eq!(r.w, LEFT_CARD_W, "左栏卡片宽度不一致");
    }
    for &c in right_cards {
        let r = card_rect(c);
        assert_eq!(r.x, RIGHT_CARD_X, "右栏卡片左缘未对齐");
        assert_eq!(r.w, RIGHT_CARD_W, "右栏卡片宽度不一致");
        assert_eq!(r.right(), OUTER_X + OUTER_W, "右栏卡片右缘未与通栏齐平");
    }
    assert_eq!(
        card_rect(left_cards[0]).y,
        card_rect(right_cards[0]).y,
        "左右双栏顶部 Y 必须齐平"
    );
    assert_eq!(
        card_rect(left_cards[left_cards.len() - 1]).bottom(),
        card_rect(right_cards[right_cards.len() - 1]).bottom(),
        "左右双栏底部外缘必须齐平"
    );

    for (i, &ca) in PANE_CARDS.iter().enumerate() {
        let a = card_rect(ca);
        assert!(
            a.bottom() <= CONTENT_H_LOGICAL,
            "卡片 #{i} 底缘 {} 超出 CONTENT_H_LOGICAL {}",
            a.bottom(),
            CONTENT_H_LOGICAL
        );
        for (j, &cb) in PANE_CARDS.iter().enumerate().skip(i + 1) {
            assert!(!overlaps(a, card_rect(cb)), "卡片 #{i} 与 #{j} 重叠");
        }
    }
}

#[test]
fn left_column_edits_share_single_vertical_axis_inside_cards() {
    let direct_card = |i: usize| {
        if i < 7 {
            PANE_CARDS[CARD_BASE]
        } else if i < 11 {
            PANE_CARDS[CARD_PERSONALITY]
        } else {
            PANE_CARDS[CARD_POS]
        }
    };
    let ov_card = |oi: usize| {
        if oi < 2 {
            PANE_CARDS[CARD_COMPUTED]
        } else if oi < 8 {
            PANE_CARDS[CARD_ENVELOPE]
        } else {
            PANE_CARDS[CARD_WEIGHTS]
        }
    };

    let mut all_edits = Vec::with_capacity(NUM_DIRECT + NUM_OVERRIDE);
    for i in 0..NUM_DIRECT {
        let r = direct_edit_rect(i);
        assert_eq!(r.x, LEFT_EDIT_X, "直接输入框 #{i} X 未对齐");
        assert_eq!(r.w, LEFT_EDIT_W, "直接输入框 #{i} 宽度不一致");
        assert!(
            inside_card_padded(r, direct_card(i), CARD_PAD_X),
            "直接输入框 #{i} 越出所属卡片内边距"
        );
        assert!(r.bottom() <= CONTENT_H_LOGICAL);
        all_edits.push(r);
    }
    for oi in 0..NUM_OVERRIDE {
        let r = override_edit_rect(oi);
        assert_eq!(r.x, LEFT_EDIT_X, "覆写输入框 #{oi} X 未对齐");
        assert_eq!(r.w, LEFT_EDIT_W, "覆写输入框 #{oi} 宽度不一致");
        assert!(
            inside_card_padded(r, ov_card(oi), CARD_PAD_X),
            "覆写输入框 #{oi} 越出所属卡片内边距"
        );
        assert!(r.bottom() <= CONTENT_H_LOGICAL);
        all_edits.push(r);
    }
    for (i, &a) in all_edits.iter().enumerate() {
        for &b in &all_edits[i + 1..] {
            assert!(!overlaps(a, b), "左栏输入框存在重叠：{a:?} vs {b:?}");
        }
    }
}

#[test]
fn right_matrices_and_pomo_bar_are_symmetric_and_non_overlapping() {
    let check_matrix = |range: std::ops::Range<usize>, card: CardSpec, name: &str| {
        let c = card_rect(card);
        let rects: Vec<LRect> = range.map(trigger_rect).collect();
        let mut min_x = i32::MAX;
        let mut max_r = i32::MIN;
        for (i, &a) in rects.iter().enumerate() {
            assert!(
                inside_card_padded(a, card, CARD_PAD_X),
                "{name} 按钮 #{i} 越出所属卡片内边距：{a:?}"
            );
            assert!(a.bottom() <= CONTENT_H_LOGICAL);
            min_x = min_x.min(a.x);
            max_r = max_r.max(a.right());
            for &b in &rects[i + 1..] {
                assert!(!overlaps(a, b), "{name} 按钮重叠：{a:?} vs {b:?}");
            }
        }
        let left_pad = min_x - c.x;
        let right_pad = c.right() - max_r;
        assert!(
            (left_pad - right_pad).abs() <= 1,
            "{name} 左右内边距不对称：left={left_pad}, right={right_pad}"
        );
    };

    check_matrix(
        0..super::super::NUM_TERRAIN_TRIGGERS,
        PANE_CARDS[CARD_TERRAIN_ACTS],
        "地形位移 4×5",
    );
    check_matrix(
        super::super::NUM_TERRAIN_TRIGGERS
            ..(super::super::NUM_TERRAIN_TRIGGERS + super::super::NUM_PROP_TRIGGERS),
        PANE_CARDS[CARD_PROPS],
        "道具演出 3×3",
    );
    check_matrix(
        (super::super::NUM_TERRAIN_TRIGGERS + super::super::NUM_PROP_TRIGGERS)
            ..super::super::NUM_TRIGGERS,
        PANE_CARDS[CARD_EXPERIMENTS],
        "隐藏实验 4×2",
    );

    // 顶部左列番茄钟 4 按钮条：在左列（TOP_LEFT_X..TOP_LEFT_X+TOP_COL_W）内对称且零重叠。
    let pomo_rects: Vec<LRect> = (0..super::super::POMO_BTNS.len())
        .map(pomo_btn_rect)
        .collect();
    for (i, &a) in pomo_rects.iter().enumerate() {
        assert!(inside_card_padded(
            a,
            PANE_CARDS[CARD_TELEMETRY],
            CARD_PAD_X
        ));
        assert!(a.bottom() <= CONTENT_H_LOGICAL);
        for &b in &pomo_rects[i + 1..] {
            assert!(!overlaps(a, b), "番茄钟按钮重叠：{a:?} vs {b:?}");
        }
    }
    let left_pad = pomo_rects[0].x - TOP_LEFT_X;
    let right_pad = (TOP_LEFT_X + TOP_COL_W) - pomo_rects[pomo_rects.len() - 1].right();
    assert!((left_pad - right_pad).abs() <= 1);
}

#[test]
fn debug_pane_buttons_and_checkboxes_sit_inside_cards() {
    for i in 0..super::super::NUM_TRIGGERS {
        let r = trigger_rect(i);
        assert_eq!(
            SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &PANE_CARDS),
            SurfaceRole::Card,
            "动作直触按钮 #{i} 必须落在卡片内"
        );
    }
    let sw_y = PANE_CARDS[CARD_SWITCHES].rect.y as i32;
    let env_y = PANE_CARDS[CARD_ENVELOPE].rect.y as i32;
    let wt_y = PANE_CARDS[CARD_WEIGHTS].rect.y as i32;
    for (x, y, w) in [
        (LEFT_INNER_X, env_y + 32, LEFT_INNER_W),
        (LEFT_INNER_X, wt_y + 32, LEFT_INNER_W),
        (RIGHT_INNER_X, sw_y + 36, 200),
        (RIGHT_INNER_X + 214, sw_y + 36, 200),
        (RIGHT_INNER_X, sw_y + 132, RIGHT_INNER_W),
    ] {
        assert_eq!(
            SurfaceRole::for_rect(x as f32, y as f32, w as f32, 21.0, &PANE_CARDS),
            SurfaceRole::Card
        );
    }
    for (i, &(label, _, _)) in super::super::POMO_BTNS.iter().enumerate() {
        let r = pomo_btn_rect(i);
        assert_eq!(
            SurfaceRole::for_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, &PANE_CARDS),
            SurfaceRole::Card,
            "番茄钟按钮「{label}」必须落在 PANE_CARDS 卡片内"
        );
    }
    let cli_card = PANE_CARDS[CARD_CLI];
    for &(label, r) in &super::super::cli_bar::CLI_BUTTON_RECTS {
        assert!(
            inside_card_padded(r, cli_card, CARD_PAD_X),
            "CLI 快捷按钮「{label}」必须落在 CLI 卡片内边距内"
        );
        assert!(r.bottom() <= CONTENT_H_LOGICAL);
    }
    for &(id, r) in &super::super::cli_bar::CLI_EDIT_RECTS {
        assert!(
            inside_card_padded(r, cli_card, CARD_PAD_X),
            "CLI 输入框 {id} 必须落在 CLI 卡片内边距内"
        );
        assert!(r.bottom() <= CONTENT_H_LOGICAL);
    }

    let bio_card = PANE_CARDS[CARD_BIO];
    let bio_inputs = super::super::bio_card::bio_all_input_rects();
    let mut bio_rects: Vec<LRect> = bio_inputs.to_vec();
    bio_rects.push(super::super::bio_card::BIO_APPLY_BTN_RECT);
    bio_rects.push(super::super::bio_card::BIO_RESET_BTN_RECT);
    for i in 0..4 {
        bio_rects.push(super::super::bio_card::bio_time_btn_rect(i));
        bio_rects.push(super::super::bio_card::bio_pace_btn_rect(i));
    }
    for (i, &a) in bio_rects.iter().enumerate() {
        assert!(
            inside_card_padded(a, bio_card, CARD_PAD_X),
            "T6 卡片控件 #{i} 越出卡片内边距：{a:?}"
        );
        assert!(a.bottom() <= CONTENT_H_LOGICAL);
        for &b in &bio_rects[i + 1..] {
            assert!(!overlaps(a, b), "T6 卡片控件重叠：{a:?} vs {b:?}");
        }
    }
}

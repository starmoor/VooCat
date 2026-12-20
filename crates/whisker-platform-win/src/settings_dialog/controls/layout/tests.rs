//! 设置面板 5 分页×3 提醒模式几何防重叠、右边界防裁切与按钮最小高度单元测试。

use super::super::super::sidebar::{PAGE_COUNT, SIDEBAR_W};
use super::super::{
    CLIENT_H, CLIENT_W, INPUT_FRAMES, input_frame_for_mode, page_cards, visible_input_frame,
};
use super::*;
use crate::ui::SurfaceRole;

fn rects_overlap(a: BoxRect, b: BoxRect) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

#[test]
fn all_pages_controls_and_frames_avoid_overlaps_and_clipping() {
    for page in 0..PAGE_COUNT {
        let cards = page_cards(page);
        for rem_mode in 0..=2 {
            let visible_layout: Vec<(i32, BoxRect, PageScope)> = LAYOUT_TABLE
                .iter()
                .filter(|&&(id, _, _, scope)| control_visible(id, scope, page, rem_mode))
                .map(|&(id, r, _, scope)| {
                    let r = if id == ID_REM_AT {
                        rem_at_frame(rem_mode).edit_inner()
                    } else {
                        r
                    };
                    (id, r, scope)
                })
                .collect();

            for &(id, r, scope) in &visible_layout {
                assert!(
                    r.x >= SIDEBAR_W
                        && r.y >= 0
                        && r.x + r.w <= CLIENT_W - 20
                        && r.y + r.h <= CLIENT_H,
                    "page={page} mode={rem_mode}: 控件 {id} 越界或触碰右缘：({},{},{},{})",
                    r.x,
                    r.y,
                    r.w,
                    r.h
                );
                if let PageScope::Page(_) = scope {
                    assert_eq!(
                        SurfaceRole::for_rect(
                            r.x as f32, r.y as f32, r.w as f32, r.h as f32, cards
                        ),
                        SurfaceRole::Card,
                        "page={page}: 分页控件 {id} 必须严格落在当前分页分组卡片内"
                    );
                } else {
                    assert_eq!(
                        SurfaceRole::for_rect(
                            r.x as f32, r.y as f32, r.w as f32, r.h as f32, cards
                        ),
                        SurfaceRole::Window,
                        "page={page}: 常驻控件 {id} 必须落在窗口底板上"
                    );
                }
            }

            for (i, &(id_a, a, _)) in visible_layout.iter().enumerate() {
                for &(id_b, b, _) in &visible_layout[i + 1..] {
                    assert!(
                        !rects_overlap(a, b),
                        "page={page} mode={rem_mode}: 控件 {id_a} 与 {id_b} 重叠"
                    );
                }
            }

            let visible_frames: Vec<(i32, BoxRect)> = INPUT_FRAMES
                .iter()
                .filter(|&&(id, _, owner)| visible_input_frame(id, owner, page, rem_mode))
                .map(|&(id, r, _)| (id, input_frame_for_mode(id, r, rem_mode)))
                .collect();
            for &(id, r) in &visible_frames {
                assert!(
                    r.x >= SIDEBAR_W && r.x + r.w <= CLIENT_W - 20 && r.y + r.h <= CLIENT_H,
                    "page={page} mode={rem_mode}: 输入外框 {id} 越界"
                );
            }
            for (i, &(id_a, a)) in visible_frames.iter().enumerate() {
                for &(id_b, b) in &visible_frames[i + 1..] {
                    assert!(
                        !rects_overlap(a, b),
                        "page={page} mode={rem_mode}: 输入外框 {id_a} 与 {id_b} 重叠"
                    );
                }
            }
        }
    }
}

#[test]
fn all_action_buttons_meet_minimum_height() {
    let button_ids = [
        ID_REM_PRUNE,
        ID_REM_TOGGLE,
        ID_REM_DEL,
        ID_REM_ADD,
        ID_REM_P1,
        ID_REM_P2,
        ID_REM_P3,
        ID_REM_P4,
        ID_REM_S1,
        ID_REM_S2,
        ID_REM_S3,
        ID_INST_NEW,
        ID_INST_STOP,
        ID_INST_DEL,
        ID_INST_RENAME,
        ID_LLM_MODEL_PICK,
        ID_LLM_MODEL_FETCH,
        ID_MOD_TOGGLE,
        ID_MOD_RELOAD,
        ID_MOD_IMPORT,
        ID_MOD_UNINSTALL,
        ID_TOKEN_REFRESH,
        ID_DATA_DIR_OPEN,
        ID_DATA_DIR_CHANGE,
        ID_CANCEL,
        ID_SAVE,
    ];
    for id in button_ids {
        let (_, r, _, _) = LAYOUT_TABLE
            .iter()
            .find(|(cid, _, _, _)| *cid == id)
            .unwrap();
        assert!(r.h >= 24, "按钮 {id} 高度 {} < 24px，存在裁字风险", r.h);
    }
}

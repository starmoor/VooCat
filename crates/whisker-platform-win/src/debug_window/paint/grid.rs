//! 调试窗口的严格网格布局常量、分组卡片表、统一矩阵排布与输入框/按钮逻辑坐标。

use whisker_render::ui::{CardSpec, DividerSpec};

use super::super::{NUM_PROP_TRIGGERS, NUM_TERRAIN_TRIGGERS};

/// 逻辑像素矩形（96 DPI 基准，实际创建控件时按窗口 DPI 缩放）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::debug_window) struct LRect {
    pub(in crate::debug_window) x: i32,
    pub(in crate::debug_window) y: i32,
    pub(in crate::debug_window) w: i32,
    pub(in crate::debug_window) h: i32,
}

impl LRect {
    pub(in crate::debug_window) const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub(in crate::debug_window) const fn edit_inner(self) -> Self {
        Self::new(self.x + 4, self.y + 2, self.w - 8, self.h - 4)
    }

    pub(in crate::debug_window) const fn with_height(self, h: i32) -> Self {
        Self { h, ..self }
    }

    #[cfg(test)]
    pub(in crate::debug_window) const fn right(self) -> i32 {
        self.x + self.w
    }

    #[cfg(test)]
    pub(in crate::debug_window) const fn bottom(self) -> i32 {
        self.y + self.h
    }
}

/// 滚动视口外框与双栏网格常量（顶部通栏、左右双栏与底部 CLI 栏外边缘严格齐平）。
pub(in crate::debug_window) const OUTER_X: i32 = 12;
pub(in crate::debug_window) const OUTER_W: i32 = 886;
pub(in crate::debug_window) const COL_GAP: i32 = 10;
pub(in crate::debug_window) const CARD_PAD_X: i32 = 12;

pub(in crate::debug_window) const LEFT_CARD_X: i32 = OUTER_X;
pub(in crate::debug_window) const LEFT_CARD_W: i32 = (OUTER_W - COL_GAP) / 2;
pub(in crate::debug_window) const RIGHT_CARD_X: i32 = LEFT_CARD_X + LEFT_CARD_W + COL_GAP;
pub(in crate::debug_window) const RIGHT_CARD_W: i32 = LEFT_CARD_W;

/// 顶部通栏双列等宽遥测区几何（左右两列各宽 420px，避免窄栏折行）。
pub(in crate::debug_window) const TOP_LEFT_X: i32 = OUTER_X + CARD_PAD_X;
pub(in crate::debug_window) const TOP_COL_W: i32 = 420;
pub(in crate::debug_window) const TOP_RIGHT_X: i32 = OUTER_X + OUTER_W - CARD_PAD_X - TOP_COL_W;
pub(in crate::debug_window) const POMO_BTN_Y: i32 = 208;
pub(in crate::debug_window) const POMO_BTN_H: i32 = 26;
const POMO_BTN_GAP: i32 = 8;

/// 左半区状态与覆写检查器的统一垂直对齐轴（标签 / 数值框 / 提示列严格对齐）。
pub(in crate::debug_window) const LEFT_INNER_X: i32 = LEFT_CARD_X + CARD_PAD_X;
pub(in crate::debug_window) const LEFT_INNER_W: i32 = LEFT_CARD_W - CARD_PAD_X * 2;
pub(in crate::debug_window) const LEFT_LABEL_W: i32 = 136;
pub(in crate::debug_window) const LEFT_EDIT_X: i32 = LEFT_INNER_X + LEFT_LABEL_W + 6;
pub(in crate::debug_window) const LEFT_EDIT_W: i32 = 80;
pub(in crate::debug_window) const LEFT_HINT_X: i32 = LEFT_EDIT_X + LEFT_EDIT_W + 10;
pub(in crate::debug_window) const LEFT_HINT_W: i32 = LEFT_INNER_X + LEFT_INNER_W - LEFT_HINT_X;
pub(in crate::debug_window) const EDIT_H: i32 = 21;
const ROW_STEP: i32 = 23;

/// 右半区交互动作总控台的内容区左缘、宽度与矩阵按钮尺寸。
pub(in crate::debug_window) const RIGHT_INNER_X: i32 = RIGHT_CARD_X + CARD_PAD_X;
pub(in crate::debug_window) const RIGHT_INNER_W: i32 = RIGHT_CARD_W - CARD_PAD_X * 2;
const MATRIX_GAP_X: i32 = 6;
const MATRIX_GAP_Y: i32 = 8;
const MATRIX_BTN_H: i32 = 30;

/// 底部全宽 CLI 快捷入口卡片的顶部 Y 与内边距左缘。
pub(in crate::debug_window) const CLI_CARD_Y: i32 = 1225;
pub(in crate::debug_window) const CLI_INNER_X: i32 = OUTER_X + CARD_PAD_X;
/// 底部全宽 T6 生理共振卡片的顶部 Y、高度与内边距范围。
pub(in crate::debug_window) const BIO_CARD_Y: i32 = 1357;
const BIO_CARD_H: i32 = 454;
pub(in crate::debug_window) const BIO_INNER_X: i32 = OUTER_X + CARD_PAD_X;
pub(in crate::debug_window) const BIO_INNER_W: i32 = OUTER_W - CARD_PAD_X * 2;

pub(in crate::debug_window) const CARD_TELEMETRY: usize = 0;
pub(in crate::debug_window) const CARD_BASE: usize = 1;
pub(in crate::debug_window) const CARD_PERSONALITY: usize = 2;
pub(in crate::debug_window) const CARD_COMPUTED: usize = 3;
pub(in crate::debug_window) const CARD_POS: usize = 4;
pub(in crate::debug_window) const CARD_ENVELOPE: usize = 5;
pub(in crate::debug_window) const CARD_WEIGHTS: usize = 6;
pub(in crate::debug_window) const CARD_TERRAIN_ACTS: usize = 7;
pub(in crate::debug_window) const CARD_PROPS: usize = 8;
pub(in crate::debug_window) const CARD_EXPERIMENTS: usize = 9;
pub(in crate::debug_window) const CARD_SWITCHES: usize = 10;
#[cfg(test)]
pub(in crate::debug_window) const CARD_CLI: usize = 11;
#[cfg(test)]
pub(in crate::debug_window) const CARD_BIO: usize = 12;

/// 滚动视口内的 13 张分组卡片（顶部通栏 + 左 6 + 右 4 + 底部全宽 CLI + 底部全宽 T6 生理共振）。
pub(in crate::debug_window) const PANE_CARDS: [CardSpec; 13] = [
    CardSpec::new(OUTER_X as f32, 10.0, OUTER_W as f32, 236.0), // 0: 顶部通栏遥测与陪伴状态
    CardSpec::new(LEFT_CARD_X as f32, 256.0, LEFT_CARD_W as f32, 201.0), // 1: 基础数值 (0-100)
    CardSpec::new(LEFT_CARD_X as f32, 467.0, LEFT_CARD_W as f32, 132.0), // 2: 性格 (0-100)
    CardSpec::new(LEFT_CARD_X as f32, 609.0, LEFT_CARD_W as f32, 86.0), // 3: 计算值（临时覆写）
    CardSpec::new(LEFT_CARD_X as f32, 705.0, LEFT_CARD_W as f32, 109.0), // 4: 位置与连跳
    CardSpec::new(LEFT_CARD_X as f32, 824.0, LEFT_CARD_W as f32, 202.0), // 5: 跳跃包络
    CardSpec::new(LEFT_CARD_X as f32, 1036.0, LEFT_CARD_W as f32, 179.0), // 6: 自主动作权重
    CardSpec::new(RIGHT_CARD_X as f32, 256.0, RIGHT_CARD_W as f32, 230.0), // 7: 地形位移与动作直触 (4×5)
    CardSpec::new(RIGHT_CARD_X as f32, 496.0, RIGHT_CARD_W as f32, 180.0), // 8: 道具演出 (3×3)
    CardSpec::new(RIGHT_CARD_X as f32, 686.0, RIGHT_CARD_W as f32, 142.0), // 9: 隐藏实验与回顾 (4×2)
    CardSpec::new(RIGHT_CARD_X as f32, 838.0, RIGHT_CARD_W as f32, 377.0), // 10: 调试开关与穿窗实验
    CardSpec::new(OUTER_X as f32, CLI_CARD_Y as f32, OUTER_W as f32, 122.0), // 11: 常用 CLI 快捷入口
    CardSpec::new(
        OUTER_X as f32,
        BIO_CARD_Y as f32,
        OUTER_W as f32,
        BIO_CARD_H as f32,
    ), // 12: 生理共振（T6 · 仅内存）
];

/// 卡片内部分组水平分隔线（左遥测区 + 右栏调试开关 + T6 生理共振四分区）。
pub(in crate::debug_window) const PANE_DIVIDERS: [DividerSpec; 6] = [
    DividerSpec {
        x0: TOP_LEFT_X as f32,
        x1: (TOP_LEFT_X + TOP_COL_W) as f32,
        y: 154.0,
    },
    DividerSpec {
        x0: RIGHT_INNER_X as f32,
        x1: (RIGHT_INNER_X + RIGHT_INNER_W) as f32,
        y: 905.0,
    },
    DividerSpec {
        x0: RIGHT_INNER_X as f32,
        x1: (RIGHT_INNER_X + RIGHT_INNER_W) as f32,
        y: 1003.0,
    },
    DividerSpec {
        x0: BIO_INNER_X as f32,
        x1: (BIO_INNER_X + BIO_INNER_W) as f32,
        y: (BIO_CARD_Y + 174) as f32,
    },
    DividerSpec {
        x0: BIO_INNER_X as f32,
        x1: (BIO_INNER_X + BIO_INNER_W) as f32,
        y: (BIO_CARD_Y + 238) as f32,
    },
    DividerSpec {
        x0: BIO_INNER_X as f32,
        x1: (BIO_INNER_X + BIO_INNER_W) as f32,
        y: (BIO_CARD_Y + 312) as f32,
    },
];

/// 按钮矩阵排布参数（列数、水平/垂直间距与按钮高度）。
#[derive(Clone, Copy)]
struct GridSpec {
    cols: i32,
    gap_x: i32,
    gap_y: i32,
    btn_h: i32,
}

/// 在指定水平区域内按统一列数与间距计算第 `idx` 个网格按钮的逻辑矩形（左右内边距对称）。
const fn grid_cell(area_x: i32, area_w: i32, top_y: i32, g: GridSpec, idx: usize) -> LRect {
    let col = (idx as i32) % g.cols;
    let row = (idx as i32) / g.cols;
    let cell_w = (area_w - g.gap_x * (g.cols - 1)) / g.cols;
    let x = area_x + col * (cell_w + g.gap_x);
    let y = top_y + row * (g.btn_h + g.gap_y);
    LRect::new(x, y, cell_w, g.btn_h)
}

/// 基于 `CardSpec` 与 `CARD_PAD_X` 计算卡片内部第 `idx` 个矩阵按钮矩形。
const fn card_grid_cell(card: CardSpec, top_offset: i32, g: GridSpec, idx: usize) -> LRect {
    let cx = card.rect.x as i32 + CARD_PAD_X;
    let cw = card.rect.w as i32 - CARD_PAD_X * 2;
    let cy = card.rect.y as i32 + top_offset;
    grid_cell(cx, cw, cy, g, idx)
}

/// 返回顶部通栏左列第 `i` 个番茄钟快捷按钮矩形（4 列等宽对称）。
pub(in crate::debug_window) const fn pomo_btn_rect(i: usize) -> LRect {
    let g = GridSpec {
        cols: 4,
        gap_x: POMO_BTN_GAP,
        gap_y: 0,
        btn_h: POMO_BTN_H,
    };
    grid_cell(TOP_LEFT_X, TOP_COL_W, POMO_BTN_Y, g, i)
}

/// 返回第 `i` 个直触按钮在右栏对应分组卡片内的对称矩阵矩形。
pub(in crate::debug_window) fn trigger_rect(i: usize) -> LRect {
    let matrix = |cols| GridSpec {
        cols,
        gap_x: MATRIX_GAP_X,
        gap_y: MATRIX_GAP_Y,
        btn_h: MATRIX_BTN_H,
    };
    if i < NUM_TERRAIN_TRIGGERS {
        card_grid_cell(PANE_CARDS[CARD_TERRAIN_ACTS], 34, matrix(4), i)
    } else if i < NUM_TERRAIN_TRIGGERS + NUM_PROP_TRIGGERS {
        card_grid_cell(
            PANE_CARDS[CARD_PROPS],
            34,
            matrix(3),
            i - NUM_TERRAIN_TRIGGERS,
        )
    } else {
        card_grid_cell(
            PANE_CARDS[CARD_EXPERIMENTS],
            34,
            matrix(4),
            i - NUM_TERRAIN_TRIGGERS - NUM_PROP_TRIGGERS,
        )
    }
}

/// 返回左栏第 `i` 个直接数值输入框的外围逻辑描框矩形（统一垂直对齐轴）。
pub(in crate::debug_window) fn direct_edit_rect(i: usize) -> LRect {
    let y = if i < 7 {
        PANE_CARDS[CARD_BASE].rect.y as i32 + 32 + i as i32 * ROW_STEP
    } else if i < 11 {
        PANE_CARDS[CARD_PERSONALITY].rect.y as i32 + 32 + (i - 7) as i32 * ROW_STEP
    } else {
        PANE_CARDS[CARD_POS].rect.y as i32 + 32 + (i - 11) as i32 * ROW_STEP
    };
    LRect::new(LEFT_EDIT_X, y, LEFT_EDIT_W, EDIT_H)
}

/// 返回左栏第 `oi` 个临时覆写数值输入框的外围逻辑描框矩形（与直接输入框共享同一对齐轴）。
pub(in crate::debug_window) fn override_edit_rect(oi: usize) -> LRect {
    let y = if oi < 2 {
        PANE_CARDS[CARD_COMPUTED].rect.y as i32 + 32 + oi as i32 * ROW_STEP
    } else if oi < 8 {
        PANE_CARDS[CARD_ENVELOPE].rect.y as i32 + 56 + (oi - 2) as i32 * ROW_STEP
    } else {
        PANE_CARDS[CARD_WEIGHTS].rect.y as i32 + 56 + (oi - 8) as i32 * ROW_STEP
    };
    LRect::new(LEFT_EDIT_X, y, LEFT_EDIT_W, EDIT_H)
}

//! 窄长型「猫咪状态」浮卡网格常量：统一左右基准线（`x = 16..152`），四段纵向分区留足呼吸感。

use whisker_render::ui::{DividerSpec, UiRect};

/// 窄长状态浮卡逻辑尺寸（1x DPI，宽高比约 1:1.68；适配苹方 15/13px 字体留足底部折行空间）。
pub(super) const CLIENT_W: i32 = 186;
pub(super) const CLIENT_H: i32 = 312;

/// 统一左右边距与有效内容宽度（所有文字、进度条、分隔线均严格对齐此基准线）。
pub(super) const PAD_X: f32 = 16.0;
pub(super) const INNER_W: f32 = CLIENT_W as f32 - PAD_X * 2.0;

/// 顶栏心境标题（左对齐）与心境百分比（右对齐）。
pub(super) const HEADER_LEFT: UiRect = UiRect::new(PAD_X, 14.0, 96.0, 22.0);
pub(super) const HEADER_RIGHT: UiRect = UiRect::new(PAD_X + 96.0, 14.0, INNER_W - 96.0, 22.0);
pub(super) const HEADER_DIVIDER: DividerSpec = DividerSpec {
    x0: PAD_X,
    x1: PAD_X + INNER_W,
    y: 44.0,
};

/// 4 条核心状态进度条纵向节奏（每项 33px，含 17px 标题行 + 4.5px 圆角条 + 8.5px 行间留白）。
pub(super) const METER_START_Y: f32 = 54.0;
pub(super) const METER_STRIDE_Y: f32 = 33.0;
pub(super) const METER_ROW_H: f32 = 17.0;
pub(super) const METER_LABEL_W: f32 = 76.0;
pub(super) const METER_BAR_OFFSET_Y: f32 = 20.0;
pub(super) const METER_BAR_H: f32 = 4.5;

pub(super) const METERS_DIVIDER: DividerSpec = DividerSpec {
    x0: PAD_X,
    x1: PAD_X + INNER_W,
    y: 188.0,
};

/// 瞬时情绪与体态体重键值行（左标签右数值严格对齐）。
pub(super) const AFFECT_KEY: UiRect = UiRect::new(PAD_X, 197.0, 48.0, 18.0);
pub(super) const AFFECT_VAL: UiRect = UiRect::new(PAD_X + 48.0, 197.0, INNER_W - 48.0, 18.0);
pub(super) const BODY_KEY: UiRect = UiRect::new(PAD_X, 220.0, 40.0, 18.0);
pub(super) const BODY_VAL: UiRect = UiRect::new(PAD_X + 40.0, 220.0, INNER_W - 40.0, 18.0);

pub(super) const FOOTER_DIVIDER: DividerSpec = DividerSpec {
    x0: PAD_X,
    x1: PAD_X + INNER_W,
    y: 246.0,
};

/// 底部两至三行自动折行轻互动提示（预留 46px 高度与 12px 底边距，防苹方大字号遮挡溢出）。
pub(super) const CARE_HINT_RECT: UiRect = UiRect::new(PAD_X, 254.0, INNER_W, 46.0);

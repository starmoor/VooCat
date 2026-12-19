//! 机械键盘透视四边形、键位布局表与拍击高亮配色辅助。

use tiny_skia::{Color, Path, PathBuilder};

use crate::cat::rgb;

/// 透视四边形（顺时针或四角约定：左上、右上、左下、右下），用于双线性映射键帽与桌沿。
#[derive(Clone, Copy)]
pub(super) struct Quad {
    pub(super) tl: [f32; 2],
    pub(super) tr: [f32; 2],
    pub(super) bl: [f32; 2],
    pub(super) br: [f32; 2],
}

impl Quad {
    pub(super) fn pt(self, u: f32, v: f32) -> [f32; 2] {
        let top_x = self.tl[0] + (self.tr[0] - self.tl[0]) * u;
        let top_y = self.tl[1] + (self.tr[1] - self.tl[1]) * u;
        let bot_x = self.bl[0] + (self.br[0] - self.bl[0]) * u;
        let bot_y = self.bl[1] + (self.br[1] - self.bl[1]) * u;
        [top_x + (bot_x - top_x) * v, top_y + (bot_y - top_y) * v]
    }

    pub(super) fn sub(self, u0: f32, v0: f32, u1: f32, v1: f32) -> Quad {
        Quad {
            tl: self.pt(u0, v0),
            tr: self.pt(u1, v0),
            bl: self.pt(u0, v1),
            br: self.pt(u1, v1),
        }
    }

    pub(super) fn shifted_y(self, dy: f32) -> Quad {
        Quad {
            tl: [self.tl[0], self.tl[1] + dy],
            tr: [self.tr[0], self.tr[1] + dy],
            bl: [self.bl[0], self.bl[1] + dy],
            br: [self.br[0], self.br[1] + dy],
        }
    }

    pub(super) fn center(self) -> [f32; 2] {
        self.pt(0.5, 0.5)
    }

    pub(super) fn path(self) -> Option<Path> {
        let mut pb = PathBuilder::new();
        pb.move_to(self.tl[0], self.tl[1]);
        pb.line_to(self.tr[0], self.tr[1]);
        pb.line_to(self.br[0], self.br[1]);
        pb.line_to(self.bl[0], self.bl[1]);
        pb.close();
        pb.finish()
    }
}

/// 单个键帽的配色语义。
#[derive(Clone, Copy)]
pub(super) enum KeyTone {
    Alpha,
    Modifier,
    Accent,
    Enter,
}

/// 4 排错位紧凑键盘布局（每排宽度总和均为 10.0 单位，兼顾错位辨识度与 192×192 像素清晰度）。
pub(super) const KEY_ROWS: [&[(f32, KeyTone)]; 4] = [
    &[
        (1.05, KeyTone::Accent),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (1.35, KeyTone::Modifier),
    ],
    &[
        (1.35, KeyTone::Modifier),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (1.05, KeyTone::Modifier),
    ],
    &[
        (1.65, KeyTone::Modifier),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (0.95, KeyTone::Alpha),
        (1.70, KeyTone::Enter),
    ],
    &[
        (1.25, KeyTone::Modifier),
        (1.15, KeyTone::Modifier),
        (4.10, KeyTone::Alpha),
        (1.15, KeyTone::Modifier),
        (1.15, KeyTone::Modifier),
        (1.20, KeyTone::Modifier),
    ],
];

pub(super) fn paw_hit(key_center: [f32; 2], paw: [f32; 2], press: f32) -> f32 {
    if press <= 0.05 {
        return 0.0;
    }
    let dx = key_center[0] - paw[0];
    let dy = (key_center[1] - (paw[1] + 2.0)) * 1.45;
    let dist = (dx * dx + dy * dy).sqrt();
    let falloff = (1.0 - dist / 14.5).clamp(0.0, 1.0);
    falloff * press
}

pub(super) fn key_color(tone: KeyTone, hit_near: f32, hit_far: f32) -> Color {
    let base = match tone {
        KeyTone::Alpha => rgb(0xF8_FA_FC),
        KeyTone::Modifier => rgb(0xCB_D5_E1),
        KeyTone::Accent => rgb(0xFB_71_85),
        KeyTone::Enter => rgb(0xF5_9E_0B),
    };
    let hit = hit_near.max(hit_far);
    if hit <= 0.05 {
        return base;
    }
    let glow = if hit_near >= hit_far {
        rgb(0xFD_E6_8A)
    } else {
        rgb(0xBA_E6_FD)
    };
    mix_color(base, glow, (hit * 0.85).clamp(0.0, 0.9))
}

fn mix_color(a: Color, b: Color, k: f32) -> Color {
    let lerp = |x: f32, y: f32| (x + (y - x) * k).clamp(0.0, 1.0);
    Color::from_rgba(
        lerp(a.red(), b.red()),
        lerp(a.green(), b.green()),
        lerp(a.blue(), b.blue()),
        lerp(a.alpha(), b.alpha()),
    )
    .unwrap_or(a)
}

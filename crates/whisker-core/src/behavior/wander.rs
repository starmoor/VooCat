//! 自主散步频率配置、等待时长抽样与目标落点计算。

use crate::geom::{Point, safe_scale};

use super::{
    Context, IDLE_MAX_EXTRA_MS, IDLE_MIN_MS,
    geom::{clamp_point, grounded_bounds},
};

/// `Normal` 模式下的最大单次散步半径（逻辑像素）。
pub(super) const WANDER_RANGE: i32 = 260;
/// `Rare` 模式下的散步间隔（45–90 秒）与较小步幅（逻辑像素）。
pub(super) const WANDER_RARE_MIN_MS: u64 = 45_000;
const WANDER_RARE_EXTRA_MS: u64 = 45_000;
const WANDER_RARE_RANGE: i32 = 160;

/// 自主散步频率。只控制发呆期满后的随机走动，不影响回窝睡觉、敲键盘或互动追逐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WanderFrequency {
    /// 停在原地，不主动随机走动。
    Off,
    /// 偶尔走几步（默认，约 45–90 秒，步幅较小）。
    #[default]
    Rare,
    /// 正常频率（约 9–16 秒，原默认节奏）。
    Normal,
}

impl WanderFrequency {
    pub fn as_str(self) -> &'static str {
        match self {
            WanderFrequency::Off => "off",
            WanderFrequency::Rare => "rare",
            WanderFrequency::Normal => "normal",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WanderFrequency::Off => "关（停在原地）",
            WanderFrequency::Rare => "偶尔",
            WanderFrequency::Normal => "正常",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Some(WanderFrequency::Off),
            "rare" => Some(WanderFrequency::Rare),
            "normal" => Some(WanderFrequency::Normal),
            _ => None,
        }
    }

    /// 抽样下一次自主散步前的发呆等待毫秒数；`Off` 返回 `u64::MAX`。
    pub(super) fn roll_delay(self, rand: u64) -> u64 {
        match self {
            WanderFrequency::Off => u64::MAX,
            WanderFrequency::Rare => WANDER_RARE_MIN_MS + rand % (WANDER_RARE_EXTRA_MS + 1),
            WanderFrequency::Normal => IDLE_MIN_MS + rand % (IDLE_MAX_EXTRA_MS + 1),
        }
    }

    /// 在当前支撑面（地面、窗顶安全带或免打扰空白带）上抽样一个按 DPI 缩放后的散步目标点。
    pub(super) fn pick_target(self, ctx: &Context, rand: u64) -> Point {
        let (min_x, max_x, ground_y) = grounded_bounds(ctx);
        if ctx.do_not_disturb && ctx.dnd_span.is_some() && max_x > min_x {
            let width = (i64::from(max_x) - i64::from(min_x)) as u64 + 1;
            let x = (i64::from(min_x) + (rand % width) as i64) as i32;
            return clamp_point(Point::new(x, ground_y), &ctx.work, &ctx.window);
        }
        let scale = safe_scale(ctx.scale);
        let base_range = if self == WanderFrequency::Rare {
            WANDER_RARE_RANGE
        } else {
            WANDER_RANGE
        };
        let range = (base_range as f32 * scale).round().max(1.0) as i32;
        let span = (range as u64) * 2 + 1;
        let offset = ((rand % span) as i64 - i64::from(range)) as i32;
        clamp_point(
            Point::new(
                ctx.window.x.saturating_add(offset).clamp(min_x, max_x),
                ground_y,
            ),
            &ctx.work,
            &ctx.window,
        )
    }
}

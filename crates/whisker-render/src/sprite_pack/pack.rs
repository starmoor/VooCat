//! 按行为键索引的序列帧形象包容器及其相位查询、合成入口。

use std::collections::BTreeMap;

use crate::frame::Frame;

use super::{DEFAULT_SPRITE_LOGICAL_SIZE, SpriteStrip, blit};

/// 按行为键（如 `"idle"` / `"walk"` / `"sleep"`）索引的序列帧形象包。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpritePack {
    strips: BTreeMap<String, SpriteStrip>,
}

impl SpritePack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, behavior_key: impl Into<String>, strip: SpriteStrip) {
        self.strips.insert(behavior_key.into(), strip);
    }

    pub fn get(&self, behavior_key: &str) -> Option<&SpriteStrip> {
        self.strips.get(behavior_key)
    }

    pub fn len(&self) -> usize {
        self.strips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strips.is_empty()
    }

    /// 按行为键与单调毫秒时间戳计算循环相位；未覆盖该行为键时返回 `0.0`。
    pub fn phase_at(&self, behavior_key: &str, elapsed_ms: u64) -> f32 {
        self.strips
            .get(behavior_key)
            .map_or(0.0, |strip| strip.phase_at(elapsed_ms))
    }

    /// 将对应行为键与相位的序列帧按目标画布尺寸最近邻缩放并底部对齐合成到 `dst`。
    /// 未覆盖该行为键或目标缓冲异常时返回 `false`，由调用方优雅回落至现有矢量骨架。
    pub fn blit_onto(
        &self,
        behavior_key: &str,
        phase: f32,
        facing_left: bool,
        dst: &mut Frame,
    ) -> bool {
        let Some(strip) = self.strips.get(behavior_key) else {
            return false;
        };
        blit::blit_strip(
            strip,
            phase,
            facing_left,
            1.0,
            dst.width as f32,
            dst.height as f32,
            dst.height as f32,
            dst,
        )
    }

    /// 按 DPI 缩放与逻辑脚底基线将序列帧最近邻合成到 `dst`（场景猫体区域使用 `FOOT_Y - CAT_TOP`）。
    /// 未覆盖该行为键或目标缓冲异常时返回 `false`，由调用方回落至矢量骨架。
    pub fn blit_onto_scaled(
        &self,
        behavior_key: &str,
        phase: f32,
        facing_left: bool,
        scale: f32,
        baseline_y_logical: f32,
        dst: &mut Frame,
    ) -> bool {
        let Some(strip) = self.strips.get(behavior_key) else {
            return false;
        };
        let s = whisker_core::geom::safe_scale(scale);
        let baseline_px = if baseline_y_logical.is_finite() && baseline_y_logical > 0.0 {
            (baseline_y_logical * s).round().min(dst.height as f32)
        } else {
            dst.height as f32
        };
        let target_px = DEFAULT_SPRITE_LOGICAL_SIZE * s;
        let max_w = target_px.min(dst.width as f32).max(1.0);
        let max_h = target_px.min(baseline_px).max(1.0);
        blit::blit_strip(strip, phase, facing_left, s, max_w, max_h, baseline_px, dst)
    }
}

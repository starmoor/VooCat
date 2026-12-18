//! PNG 序列帧形象包渲染：按行为键映射横向条带，支持帧率驱动相位、DPI 最近邻放大、脚底贴地对齐、水平镜像与安全预乘合成。
//!
//! 子模块导航：PNG 头预检与边界校验 `png`，最近邻缩放与预乘合成 `blit`。

use std::{collections::BTreeMap, fmt};

use crate::frame::Frame;

mod blit;
mod png;
use png::{checked_rgba_bytes, parse_png_ihdr_dims};

/// 单张条带允许的最大宽高（像素）。
pub const MAX_STRIP_DIM: u32 = 4096;
/// 单张条带解码后 RGBA 像素缓冲上限（4 MiB）。
pub const MAX_STRIP_BYTES: usize = 4 * 1024 * 1024;
/// 单条序列帧允许的最大帧数。
pub const MAX_FRAMES_PER_STRIP: u32 = 64;
/// 未显式指定或非法帧率时的默认播放帧率（帧/秒）。
pub const DEFAULT_SPRITE_FPS: u32 = 8;
/// 允许的最大播放帧率上限（帧/秒）。
pub const MAX_SPRITE_FPS: u32 = 60;
/// 场景猫体区域内序列帧的默认目标逻辑尺寸（宽与高上限，逻辑像素），与 `192×288` 矢量猫体量及像素风整数倍放大对齐。
pub const DEFAULT_SPRITE_LOGICAL_SIZE: f32 = 128.0;

/// 将 `fps` 规范化到 `1..=MAX_SPRITE_FPS`（`0` 回退至 `DEFAULT_SPRITE_FPS`）。
pub fn normalize_fps(fps: u32) -> u32 {
    if fps == 0 {
        DEFAULT_SPRITE_FPS
    } else {
        fps.min(MAX_SPRITE_FPS)
    }
}

/// 序列帧形象包校验或解码失败原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteError(String);

impl SpriteError {
    fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl fmt::Display for SpriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SpriteError {}

/// 单帧预乘 RGBA8888 序列帧及其锚点偏移（逻辑像素，相对水平居中与脚底基线）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteFrame {
    pub width: u32,
    pub height: u32,
    pub anchor_x: i32,
    pub anchor_y: i32,
    /// 预乘 alpha 的 RGBA8888 像素缓冲，行优先。
    pub rgba: Vec<u8>,
}

impl SpriteFrame {
    /// 从已预乘 RGBA8888 字节构造单帧并校验尺寸与字节数。
    pub fn from_premul_rgba(
        width: u32,
        height: u32,
        anchor_x: i32,
        anchor_y: i32,
        rgba: Vec<u8>,
    ) -> Result<Self, SpriteError> {
        let expected = checked_rgba_bytes(width, height)?;
        if rgba.len() != expected {
            return Err(SpriteError::new(format!(
                "序列帧字节数不匹配：期望 {expected}，实际 {}",
                rgba.len()
            )));
        }
        Ok(Self {
            width,
            height,
            anchor_x,
            anchor_y,
            rgba,
        })
    }
}

/// 横向序列帧条带：按归一化相位 `phase ∈ [0.0, 1.0]` 或 `fps` 确定性取帧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteStrip {
    frames: Vec<SpriteFrame>,
    fps: u32,
}

impl SpriteStrip {
    /// 从已预乘 RGBA8888 横向条带切分出多帧，严格执行尺寸与 4 MiB 内存边界校验（默认 `DEFAULT_SPRITE_FPS`）。
    pub fn from_horizontal_rgba(
        strip_width: u32,
        strip_height: u32,
        frame_width: u32,
        frame_count: u32,
        anchor: (i32, i32),
        rgba: &[u8],
    ) -> Result<Self, SpriteError> {
        if frame_width == 0 || frame_count == 0 || frame_count > MAX_FRAMES_PER_STRIP {
            return Err(SpriteError::new(format!(
                "序列帧参数非法：frame_width={frame_width}, frame_count={frame_count}（允许 1..={MAX_FRAMES_PER_STRIP}）"
            )));
        }
        let expected_strip_w = frame_width
            .checked_mul(frame_count)
            .ok_or_else(|| SpriteError::new("条带总宽度溢出"))?;
        if expected_strip_w != strip_width {
            return Err(SpriteError::new(format!(
                "条带宽度 {strip_width} 与 frame_width({frame_width}) × frame_count({frame_count}) 不一致"
            )));
        }
        let total_bytes = checked_rgba_bytes(strip_width, strip_height)?;
        if rgba.len() != total_bytes {
            return Err(SpriteError::new(format!(
                "条带字节数不匹配：期望 {total_bytes}，实际 {}",
                rgba.len()
            )));
        }

        let strip_stride = strip_width as usize * 4;
        let frame_stride = frame_width as usize * 4;
        let frame_bytes = frame_stride * strip_height as usize;
        let mut frames = Vec::with_capacity(frame_count as usize);

        for idx in 0..frame_count as usize {
            let mut buf = vec![0u8; frame_bytes];
            let x_off = idx * frame_stride;
            for row in 0..strip_height as usize {
                let src_start = row * strip_stride + x_off;
                let dst_start = row * frame_stride;
                buf[dst_start..dst_start + frame_stride]
                    .copy_from_slice(&rgba[src_start..src_start + frame_stride]);
            }
            frames.push(SpriteFrame {
                width: frame_width,
                height: strip_height,
                anchor_x: anchor.0,
                anchor_y: anchor.1,
                rgba: buf,
            });
        }
        Ok(Self {
            frames,
            fps: DEFAULT_SPRITE_FPS,
        })
    }

    /// 从 PNG 字节流解码横向序列帧条带（解码前先做 IHDR 尺寸预检防解压炸弹，复用 `tiny-skia` 预乘解码，零新增依赖）。
    pub fn from_png_bytes(
        png_bytes: &[u8],
        frame_width: u32,
        frame_count: u32,
        anchor: (i32, i32),
    ) -> Result<Self, SpriteError> {
        parse_png_ihdr_dims(png_bytes)?;
        let pixmap = tiny_skia::Pixmap::decode_png(png_bytes)
            .map_err(|e| SpriteError::new(format!("PNG 解码失败：{e}")))?;
        Self::from_horizontal_rgba(
            pixmap.width(),
            pixmap.height(),
            frame_width,
            frame_count,
            anchor,
            pixmap.data(),
        )
    }

    /// 从 PNG 字节流按帧数自动切分横向序列帧条带（先验帧数与 IHDR 尺寸/整除性，再复用 `from_png_bytes` 解码）。
    pub fn from_png_strip(
        png_bytes: &[u8],
        frame_count: u32,
        anchor: (i32, i32),
    ) -> Result<Self, SpriteError> {
        if frame_count == 0 || frame_count > MAX_FRAMES_PER_STRIP {
            return Err(SpriteError::new(format!(
                "序列帧参数非法：frame_count={frame_count}（允许 1..={MAX_FRAMES_PER_STRIP}）"
            )));
        }
        let (width, _) = parse_png_ihdr_dims(png_bytes)?;
        if width % frame_count != 0 {
            return Err(SpriteError::new(format!(
                "条带宽度 {width} 不能被 frames={frame_count} 整除"
            )));
        }
        Self::from_png_bytes(png_bytes, width / frame_count, frame_count, anchor)
    }

    /// 设置播放帧率（自动规范化至 `1..=MAX_SPRITE_FPS`）。
    pub fn with_fps(mut self, fps: u32) -> Self {
        self.fps = normalize_fps(fps);
        self
    }

    /// 返回当前规范化后的播放帧率（帧/秒）。
    pub fn fps(&self) -> u32 {
        self.fps
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// 按单调毫秒时间戳与 `fps` 计算循环归一化相位 `[0.0, 1.0)`（整数运算避免长时漂移与溢出）。
    pub fn phase_at(&self, elapsed_ms: u64) -> f32 {
        let count = self.frames.len() as u64;
        if count <= 1 {
            return 0.0;
        }
        let fps = u64::from(normalize_fps(self.fps));
        let period_ticks = u128::from(count) * 1000;
        let ticks = (u128::from(elapsed_ms) * u128::from(fps)) % period_ticks;
        (ticks as f64 / period_ticks as f64) as f32
    }

    /// 按归一化相位 `phase ∈ [0.0, 1.0]` 确定性计算帧索引；非有限值回退到 `0`。
    pub fn frame_index(&self, phase: f32) -> usize {
        let count = self.frames.len();
        if count <= 1 || !phase.is_finite() {
            return 0;
        }
        let p = phase.clamp(0.0, 1.0);
        if p >= 1.0 {
            return count - 1;
        }
        ((p * count as f32).floor() as usize).min(count - 1)
    }

    pub fn frame_at(&self, phase: f32) -> &SpriteFrame {
        &self.frames[self.frame_index(phase)]
    }
}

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

#[cfg(test)]
mod tests;

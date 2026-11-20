//! PNG 序列帧形象包渲染原型：按行为键映射横向条带，支持相位取帧、水平镜像与安全预乘合成。

use std::{collections::BTreeMap, fmt};

use crate::frame::Frame;

/// 单张条带允许的最大宽高（像素）。
pub const MAX_STRIP_DIM: u32 = 4096;
/// 单张条带解码后 RGBA 像素缓冲上限（4 MiB）。
pub const MAX_STRIP_BYTES: usize = 4 * 1024 * 1024;
/// 单条序列帧允许的最大帧数。
pub const MAX_FRAMES_PER_STRIP: u32 = 64;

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

/// 单帧预乘 RGBA8888 序列帧及其锚点偏移（相对目标画布中心）。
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

/// 横向序列帧条带：按归一化相位 `phase ∈ [0.0, 1.0]` 确定性取帧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteStrip {
    frames: Vec<SpriteFrame>,
}

impl SpriteStrip {
    /// 从已预乘 RGBA8888 横向条带切分出多帧，严格执行尺寸与 4 MiB 内存边界校验。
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
        Ok(Self { frames })
    }

    /// 从 PNG 字节流解码横向序列帧条带（复用 `tiny-skia` 预乘解码，零新增依赖）。
    pub fn from_png_bytes(
        png_bytes: &[u8],
        frame_width: u32,
        frame_count: u32,
        anchor: (i32, i32),
    ) -> Result<Self, SpriteError> {
        if png_bytes.is_empty() {
            return Err(SpriteError::new("PNG 数据为空"));
        }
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

    pub fn frame_count(&self) -> usize {
        self.frames.len()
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

    /// 将对应行为键与相位的序列帧居中安全预乘合成到 `dst`。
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
        let Some(expected_dst_len) = (dst.width as usize)
            .checked_mul(dst.height as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return false;
        };
        if dst.width == 0 || dst.height == 0 || dst.rgba.len() < expected_dst_len {
            return false;
        }

        let frame = strip.frame_at(phase);
        let fit_scale = (dst.width as f32 / frame.width as f32)
            .min(dst.height as f32 / frame.height as f32)
            .min(1.0);
        let draw_w = ((frame.width as f32 * fit_scale).round() as u32).max(1);
        let draw_h = ((frame.height as f32 * fit_scale).round() as u32).max(1);

        let origin_x = (i64::from(dst.width) - i64::from(draw_w)) / 2 + i64::from(frame.anchor_x);
        let origin_y = (i64::from(dst.height) - i64::from(draw_h)) / 2 + i64::from(frame.anchor_y);
        let dst_w = i64::from(dst.width);
        let dst_h = i64::from(dst.height);

        let y_start = origin_y.max(0);
        let y_end = (origin_y + i64::from(draw_h)).min(dst_h);
        let x_start = origin_x.max(0);
        let x_end = (origin_x + i64::from(draw_w)).min(dst_w);
        if x_start >= x_end || y_start >= y_end {
            return true;
        }

        let dst_stride = dst.width as usize * 4;
        let src_stride = frame.width as usize * 4;
        for dy in y_start..y_end {
            let local_y = (dy - origin_y) as u64;
            let sy = ((local_y * u64::from(frame.height)) / u64::from(draw_h))
                .min(u64::from(frame.height - 1)) as usize;
            let src_row = sy * src_stride;
            let dst_row = dy as usize * dst_stride;
            for dx in x_start..x_end {
                let local_x = (dx - origin_x) as u64;
                let mut sx = ((local_x * u64::from(frame.width)) / u64::from(draw_w))
                    .min(u64::from(frame.width - 1)) as usize;
                if facing_left {
                    sx = frame.width as usize - 1 - sx;
                }
                let si = src_row + sx * 4;
                let sa = frame.rgba[si + 3];
                if sa == 0 {
                    continue;
                }
                let di = dst_row + dx as usize * 4;
                if sa == 255 {
                    dst.rgba[di..di + 4].copy_from_slice(&frame.rgba[si..si + 4]);
                } else {
                    let inv = 255 - u32::from(sa);
                    for c in 0..4 {
                        let blended = u32::from(frame.rgba[si + c])
                            + (u32::from(dst.rgba[di + c]) * inv + 127) / 255;
                        dst.rgba[di + c] = blended.min(255) as u8;
                    }
                }
            }
        }
        true
    }
}

fn checked_rgba_bytes(width: u32, height: u32) -> Result<usize, SpriteError> {
    if width == 0 || height == 0 {
        return Err(SpriteError::new("序列帧宽高不能为 0"));
    }
    if width > MAX_STRIP_DIM || height > MAX_STRIP_DIM {
        return Err(SpriteError::new(format!(
            "序列帧尺寸 {width}×{height} 超过上限 {MAX_STRIP_DIM}"
        )));
    }
    let bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| SpriteError::new("序列帧像素字节数溢出"))?;
    if bytes > MAX_STRIP_BYTES {
        return Err(SpriteError::new(format!(
            "序列帧解码内存 {bytes} 字节超过上限 {MAX_STRIP_BYTES}"
        )));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_frame_strip() -> SpriteStrip {
        // 4×2 条带，拆成 2 帧，每帧 2×2：
        // 帧 0 左侧红 (255,0,0,255)，右侧透明；帧 1 左侧绿 (0,255,0,255)，右侧蓝 (0,0,255,255)。
        let mut rgba = vec![0u8; 4 * 2 * 4];
        let mut put = |x: usize, y: usize, px: [u8; 4]| {
            let i = (y * 4 + x) * 4;
            rgba[i..i + 4].copy_from_slice(&px);
        };
        for y in 0..2 {
            put(0, y, [255, 0, 0, 255]);
            put(2, y, [0, 255, 0, 255]);
            put(3, y, [0, 0, 255, 255]);
        }
        SpriteStrip::from_horizontal_rgba(4, 2, 2, 2, (0, 0), &rgba).unwrap()
    }

    #[test]
    fn strip_slices_phases_and_png_roundtrip_cleanly() {
        let strip = two_frame_strip();
        assert_eq!(strip.frame_count(), 2);
        assert_eq!(strip.frame_index(0.0), 0);
        assert_eq!(strip.frame_index(0.49), 0);
        assert_eq!(strip.frame_index(0.5), 1);
        assert_eq!(strip.frame_index(1.0), 1);
        assert_eq!(strip.frame_index(-1.0), 0);
        assert_eq!(strip.frame_index(2.5), 1);
        assert_eq!(strip.frame_index(f32::NAN), 0);

        // PNG 往返解码测试（复用 Frame::encode_png）。
        let mut raw = Frame::empty(4, 2);
        raw.rgba[0..4].copy_from_slice(&[200, 100, 50, 255]);
        raw.rgba[2 * 4..2 * 4 + 4].copy_from_slice(&[50, 180, 220, 255]);
        let png = raw.encode_png().unwrap();
        let decoded = SpriteStrip::from_png_bytes(&png, 2, 2, (0, 0)).unwrap();
        assert_eq!(decoded.frame_count(), 2);
        assert_eq!(&decoded.frame_at(0.0).rgba[0..4], &[200, 100, 50, 255]);
        assert_eq!(&decoded.frame_at(1.0).rgba[0..4], &[50, 180, 220, 255]);
    }

    #[test]
    fn blit_supports_horizontal_mirror_and_graceful_fallback() {
        let mut pack = SpritePack::new();
        pack.insert("walk", two_frame_strip());
        assert_eq!(pack.len(), 1);
        assert!(!pack.is_empty());

        // 未覆盖的行为键返回 false，不修改目标缓冲。
        let mut untouched = Frame::empty(4, 4);
        assert!(!pack.blit_onto("sleep", 0.0, false, &mut untouched));
        assert!(untouched.rgba.iter().all(|&b| b == 0));

        // 帧 1 居中贴到 2×2 画布：左绿右蓝；facing_left 水平镜像后左蓝右绿。
        let mut right = Frame::empty(2, 2);
        assert!(pack.blit_onto("walk", 0.75, false, &mut right));
        assert_eq!(right.pixel(0, 0), Some([0, 255, 0, 255]));
        assert_eq!(right.pixel(1, 0), Some([0, 0, 255, 255]));

        let mut left = Frame::empty(2, 2);
        assert!(pack.blit_onto("walk", 0.75, true, &mut left));
        assert_eq!(left.pixel(0, 0), Some([0, 0, 255, 255]));
        assert_eq!(left.pixel(1, 0), Some([0, 255, 0, 255]));
    }

    #[test]
    fn rejects_oversized_zero_and_malformed_strips() {
        // 零宽高、零帧数、超帧数、宽高不匹配。
        assert!(SpriteStrip::from_horizontal_rgba(0, 2, 2, 1, (0, 0), &[]).is_err());
        assert!(SpriteStrip::from_horizontal_rgba(2, 0, 2, 1, (0, 0), &[]).is_err());
        assert!(SpriteStrip::from_horizontal_rgba(2, 2, 2, 0, (0, 0), &[]).is_err());
        assert!(
            SpriteStrip::from_horizontal_rgba(130, 2, 2, MAX_FRAMES_PER_STRIP + 1, (0, 0), &[])
                .is_err()
        );
        assert!(SpriteStrip::from_horizontal_rgba(5, 2, 2, 2, (0, 0), &[0; 40]).is_err());
        // 超 4 MiB（1025 × 1025 × 4 > 4 MiB）或超 4096 边长。
        assert!(
            SpriteStrip::from_horizontal_rgba(1025, 1025, 1025, 1, (0, 0), &[])
                .unwrap_err()
                .to_string()
                .contains("超过上限")
        );
        assert!(
            SpriteStrip::from_horizontal_rgba(
                MAX_STRIP_DIM + 1,
                1,
                MAX_STRIP_DIM + 1,
                1,
                (0, 0),
                &[]
            )
            .unwrap_err()
            .to_string()
            .contains("超过上限")
        );
        // 锚点偏移到画布外时安全裁切不 panic。
        let mut pack = SpritePack::new();
        pack.insert(
            "idle",
            SpriteStrip::from_horizontal_rgba(2, 2, 2, 1, (500, -500), &[255; 16]).unwrap(),
        );
        let mut tiny = Frame::empty(4, 4);
        assert!(pack.blit_onto("idle", 0.0, false, &mut tiny));
        assert!(tiny.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn scene_uses_sprite_when_matched_and_falls_back_to_vector_otherwise() {
        let mut pack = SpritePack::new();
        pack.insert("idle", two_frame_strip());
        let rig = whisker_core::rig::RigPose::from_pose(&whisker_core::pose::Pose::default());
        let look = crate::cat::Look::orange();

        let vector = crate::scene::render_rig_with_sprite(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            crate::scene::ShadowStyle::Dark,
            None,
        )
        .unwrap();
        let matched = crate::scene::render_rig_with_sprite(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            crate::scene::ShadowStyle::Dark,
            Some(crate::scene::SpriteOverlay {
                pack: &pack,
                behavior_key: "idle",
                phase: 0.25,
            }),
        )
        .unwrap();
        let unmatched = crate::scene::render_rig_with_sprite(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            crate::scene::ShadowStyle::Dark,
            Some(crate::scene::SpriteOverlay {
                pack: &pack,
                behavior_key: "sleep",
                phase: 0.25,
            }),
        )
        .unwrap();

        assert_ne!(matched.frame.rgba, vector.frame.rgba);
        assert_eq!(unmatched.frame.rgba, vector.frame.rgba);
    }
}

//! 透明 PNG 萌态贴纸导出辅助（ID-55）：渲染 384×384 高清透明帧并安全落盘至 `stickers/` 目录。

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use whisker_core::{
    gaze::CoverPhase,
    rig::RigPose,
    time::{LocalDay, MonoMs, UnixMs, local_parts},
};
use whisker_render::cat::Look;

use super::super::App;

/// 贴纸子目录名（位于用户数据目录下）。
pub(in crate::runtime) const STICKERS_SUBDIR: &str = "stickers";

/// 将 `LocalDay`（以 1970-01-01 为 0）换算为公历 `(年, 月, 日)`（Howard Hinnant 算法）。
fn civil_from_days(day: LocalDay) -> (i32, u32, u32) {
    let z = i64::from(day.0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m as u32, d as u32)
}

/// 生成本地时间戳字符串 `YYYYMMDD-HHMMSS`。
fn format_timestamp(unix: UnixMs, offset_secs: i32) -> String {
    let (day, time) = local_parts(unix, offset_secs);
    let (y, mo, d) = civil_from_days(day);
    let hour = time.0 / 60;
    let minute = time.0 % 60;
    let secs = ((unix.0 / 1000) as i64 + i64::from(offset_secs)).rem_euclid(60) as u32;
    format!("{y:04}{mo:02}{d:02}-{hour:02}{minute:02}{secs:02}")
}

/// 渲染 `384×384` 高清透明贴纸帧并编码为 PNG，不覆盖已有文件地写入 `<base_dir>/stickers/voocat-sticker-<timestamp>.png`。
pub(in crate::runtime) fn export_sticker_to_dir(
    rig: &RigPose,
    look: &Look,
    base_dir: &Path,
    unix: UnixMs,
    offset_secs: i32,
) -> io::Result<PathBuf> {
    let frame = whisker_render::sticker::render_transparent_sticker(
        rig,
        look,
        whisker_render::sticker::DEFAULT_STICKER_SCALE,
    )?;
    let png = frame.encode_png()?;
    let stickers_dir = base_dir.join(STICKERS_SUBDIR);
    fs::create_dir_all(&stickers_dir)?;

    let stamp = format_timestamp(unix, offset_secs);
    for seq in 0u32..1000 {
        let name = if seq == 0 {
            format!("voocat-sticker-{stamp}.png")
        } else {
            format!("voocat-sticker-{stamp}-{seq}.png")
        };
        let path = stickers_dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(&png).and_then(|()| file.sync_data()) {
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "同秒贴纸文件数量已达上限",
    ))
}

impl App {
    /// 拍一张高清透明 PNG 贴纸并落盘至用户数据目录的 `stickers/`；静默/隐私门控态直接拦截返回 `Ok(None)`。
    pub(in crate::runtime) fn export_transparent_sticker(
        &mut self,
        now: MonoMs,
    ) -> io::Result<Option<PathBuf>> {
        if self.world.is_onboarding()
            || self.world.is_departing()
            || self.world.perception().password_focus
            || self.world.cover_phase() != CoverPhase::Off
        {
            return Ok(None);
        }
        let rig = self.world.rig_pose(self.world.last_tick().unwrap_or(now));
        let unix = self.clock.unix();
        let offset = self.local_offset(now);
        let path = export_sticker_to_dir(&rig, &self.look, &self.dirs.home, unix, offset)?;
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::pose::{BodyMode, Emotion, Pose};

    fn png_dimensions(bytes: &[u8]) -> (u32, u32) {
        assert!(bytes.len() >= 24, "PNG 字节数过短");
        assert_eq!(
            &bytes[..8],
            b"\x89PNG\r\n\x1a\n",
            "导出文件必须具备标准 PNG 魔数"
        );
        assert_eq!(&bytes[12..16], b"IHDR", "首个块必须为 IHDR");
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        (w, h)
    }

    #[test]
    fn export_sticker_writes_384x384_png_creates_dir_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("voocat-r101-sticker-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let rig = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            ..Pose::default()
        });
        let unix = UnixMs(1_766_188_800_000);
        let p1 = export_sticker_to_dir(&rig, &Look::orange(), &dir, unix, 8 * 3600)
            .expect("首次导出透明贴纸应成功");
        assert!(p1.exists());
        assert_eq!(
            p1.parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str()),
            Some(STICKERS_SUBDIR)
        );
        let bytes1 = fs::read(&p1).expect("应能读取导出的 PNG");
        assert_eq!(png_dimensions(&bytes1), (384, 384));

        // 同秒二次导出不得覆盖已有文件，应自动递增后缀。
        let p2 = export_sticker_to_dir(&rig, &Look::orange(), &dir, unix, 8 * 3600)
            .expect("同秒二次导出应自动避重");
        assert_ne!(p1, p2);
        assert!(p2.exists());
        let bytes2 = fs::read(&p2).expect("应能读取第二张 PNG");
        assert_eq!(png_dimensions(&bytes2), (384, 384));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transparent_sticker_supports_all_accessories_with_clear_diff() {
        use whisker_render::cat::{ACCESSORIES, AccessoryKind};
        use whisker_render::sticker::{DEFAULT_STICKER_SCALE, render_transparent_sticker};

        let rig = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            ..Pose::default()
        });
        let plain = render_transparent_sticker(&rig, &Look::orange(), DEFAULT_STICKER_SCALE)
            .expect("无配饰贴纸应成功渲染");
        for kind in ACCESSORIES
            .into_iter()
            .filter(|k| *k != AccessoryKind::None)
        {
            let look = Look::orange().with_accessory(kind);
            let frame = render_transparent_sticker(&rig, &look, DEFAULT_STICKER_SCALE)
                .expect("带配饰贴纸应成功渲染");
            assert_eq!((frame.width, frame.height), (384, 384));
            let diag = frame.diagnostics();
            assert!(
                !diag.empty && !diag.is_clipped,
                "{kind:?} 贴纸裁切: {diag:?}"
            );
            for (x, y) in [(0, 0), (383, 0), (0, 383), (383, 383)] {
                assert!(!frame.is_opaque_at(x, y), "{kind:?} 角点 ({x},{y}) 应透明");
            }
            assert_ne!(
                frame.rgba, plain.rgba,
                "{kind:?} 贴纸应与无配饰存在清晰差异"
            );
        }
    }
}

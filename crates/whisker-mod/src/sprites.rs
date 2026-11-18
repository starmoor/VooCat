//! 声明式序列帧清单 `sprites.toml` 与安全 PNG 资产读取：严守相对路径、禁符号链接、512 KiB 体积与 PNG 魔数校验。

use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::error::ModError;

/// `sprites.toml` 清单文件大小上限（64 KiB）。
pub const MAX_SPRITES_MANIFEST_BYTES: u64 = 64 * 1024;
/// 单张序列帧 PNG 文件大小上限（512 KiB）。
pub const MAX_SPRITE_PNG_BYTES: u64 = 512 * 1024;
/// 单个 mod 最多声明的序列帧条带数量。
pub const MAX_SPRITE_STRIPS: usize = 16;
/// 单条序列帧允许的最大帧数（`1..=64`）。
pub const MAX_SPRITE_FRAMES: u32 = 64;
/// 单条序列帧允许的最大帧率（`1..=60`）。
pub const MAX_SPRITE_FPS: u32 = 60;
/// 标准 8 字节 PNG 文件头魔数。
pub const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn default_fps() -> u32 {
    8
}

/// 单条横向序列帧条带的声明式元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteStripSpec {
    /// 相对于本 mod 根目录的 PNG 路径（如 `"sprites/idle.png"`）。
    pub file: String,
    /// 横向帧数（`1..=64`）。
    pub frames: u32,
    /// 播放帧率（`1..=60`，默认 8）。
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// 相对画布中心的水平锚点偏移（像素）。
    #[serde(default)]
    pub anchor_x: i32,
    /// 相对画布中心的垂直锚点偏移（像素）。
    #[serde(default)]
    pub anchor_y: i32,
}

/// 单个 mod 解析校验后的序列帧形象包清单。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SpritePackSpec {
    pub strips: BTreeMap<String, SpriteStripSpec>,
}

impl SpritePackSpec {
    /// 解析并校验 `sprites.toml` 文本。
    pub fn parse(text: &str) -> Result<Self, String> {
        let strips: BTreeMap<String, SpriteStripSpec> =
            toml::from_str(text).map_err(|e| format!("sprites.toml 读不出来：{e}"))?;
        if strips.len() > MAX_SPRITE_STRIPS {
            return Err(format!(
                "sprites.toml 里的条带太多（{} > {MAX_SPRITE_STRIPS}）",
                strips.len()
            ));
        }
        for (behavior_key, spec) in &strips {
            if !is_valid_behavior_key(behavior_key) {
                return Err(format!("sprites.toml 的行为键不合规：{behavior_key}"));
            }
            if !(1..=MAX_SPRITE_FRAMES).contains(&spec.frames) {
                return Err(format!(
                    "sprites.toml 中 {behavior_key} 的 frames 超出 1..={MAX_SPRITE_FRAMES}：{}",
                    spec.frames
                ));
            }
            if !(1..=MAX_SPRITE_FPS).contains(&spec.fps) {
                return Err(format!(
                    "sprites.toml 中 {behavior_key} 的 fps 超出 1..={MAX_SPRITE_FPS}：{}",
                    spec.fps
                ));
            }
            validate_rel_png_path(&spec.file).map_err(|reason| {
                format!("sprites.toml 中 {behavior_key} 的 file 不合规：{reason}")
            })?;
        }
        Ok(Self { strips })
    }

    /// 从 mod 目录读取可选的 `sprites.toml`：不存在返回 `Ok(None)`，超限/符号链接/格式错返回 `Err`。
    pub fn load_optional(dir: &Path) -> Result<Option<Self>, String> {
        let path = dir.join("sprites.toml");
        if std::fs::symlink_metadata(&path).is_err() {
            return Ok(None);
        }
        let text = crate::manifest::read_small_text(&path, MAX_SPRITES_MANIFEST_BYTES, "")?;
        Self::parse(&text).map(Some)
    }
}

/// 从指定 mod 目录安全读取相对路径 PNG 资产：拒绝路径穿越、绝对路径、符号链接、超 512 KiB 与非 PNG 魔数。
pub fn read_sprite_png(mod_dir: &Path, rel_path: &str) -> Result<Vec<u8>, ModError> {
    let rel = validate_rel_png_path(rel_path).map_err(ModError::config)?;
    let mut cur = mod_dir.to_path_buf();
    for comp in rel.components() {
        cur.push(comp.as_os_str());
        let meta = std::fs::symlink_metadata(&cur)
            .map_err(|e| ModError::config(format!("序列帧资产 {rel_path} 读不出来：{e}")))?;
        if meta.file_type().is_symlink() {
            return Err(ModError::config(format!(
                "序列帧资产 {rel_path} 经过符号链接，拒绝读取"
            )));
        }
    }
    let meta = std::fs::symlink_metadata(&cur)
        .map_err(|e| ModError::config(format!("序列帧资产 {rel_path} 读不出来：{e}")))?;
    if !meta.is_file() {
        return Err(ModError::config(format!(
            "序列帧资产 {rel_path} 不是普通文件"
        )));
    }
    if meta.len() > MAX_SPRITE_PNG_BYTES {
        return Err(ModError::config(format!(
            "序列帧资产 {rel_path} 体积 {} 字节超过上限 {MAX_SPRITE_PNG_BYTES}",
            meta.len()
        )));
    }
    let bytes = crate::manifest::read_bounded_bytes(&cur, MAX_SPRITE_PNG_BYTES)
        .map_err(|e| ModError::config(format!("序列帧资产 {rel_path} 读不出来：{e}")))?
        .ok_or_else(|| {
            ModError::config(format!(
                "序列帧资产 {rel_path} 超过上限 {MAX_SPRITE_PNG_BYTES} 字节"
            ))
        })?;
    if bytes.len() < PNG_MAGIC.len() || &bytes[..PNG_MAGIC.len()] != PNG_MAGIC {
        return Err(ModError::config(format!(
            "序列帧资产 {rel_path} 不是合法 PNG（文件头魔数不匹配）"
        )));
    }
    Ok(bytes)
}

fn is_valid_behavior_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 48
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn validate_rel_png_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.len() > 256 {
        return Err("路径不能为空且不能超过 256 字节".into());
    }
    if raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return Err(format!("禁止绝对路径或反斜杠：{raw}"));
    }
    let mut out = PathBuf::new();
    let mut parts = 0usize;
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains(':') {
                    return Err(format!("路径不能含盘符：{raw}"));
                }
                out.push(seg);
                parts += 1;
            }
            _ => return Err(format!("仅允许干净相对路径（禁止 .. 或绝对路径）：{raw}")),
        }
    }
    if parts == 0 {
        return Err("路径不能为空".into());
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.ends_with(".png") {
        return Err(format!("仅支持 .png 文件：{raw}"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use serde_json::json;

    use super::*;
    use crate::{HostFns, ModHost, testkit::fixture};

    fn minimal_png() -> Vec<u8> {
        let mut out = PNG_MAGIC.to_vec();
        // 附加最小占位块，供魔数与字节读取单测使用。
        out.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]);
        out
    }

    #[test]
    fn valid_sprites_manifest_and_png_load_through_host() {
        let fx = fixture();
        let mod_dir = fx.root.join("pixel-cat");
        std::fs::create_dir_all(mod_dir.join("sprites")).unwrap();
        std::fs::write(
            mod_dir.join("mod.toml"),
            "id = \"pixel-cat\"\nname = \"像素猫\"\nversion = \"0.1.0\"\napi_version = 2\npriority = 20\ncapabilities = [\"sprites\"]\n",
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("sprites.toml"),
            "[idle]\nfile = \"sprites/idle.png\"\nframes = 4\nfps = 8\nanchor_x = 0\nanchor_y = 2\n",
        )
        .unwrap();
        let png = minimal_png();
        std::fs::write(mod_dir.join("sprites/idle.png"), &png).unwrap();

        let (host, reports) = ModHost::load(
            &fx.root,
            Rc::new(HostFns {
                state: Rc::new(|| json!({})),
                now_ms: Rc::new(|| 0),
            }),
        );
        assert!(reports.iter().all(|r| r.ok), "{reports:?}");
        let packs = host.sprite_packs();
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].0, "pixel-cat");
        assert_eq!(packs[0].1.strips["idle"].frames, 4);
        assert_eq!(packs[0].1.strips["idle"].fps, 8);

        let loaded = host
            .read_sprite_png("pixel-cat", "sprites/idle.png")
            .unwrap();
        assert_eq!(loaded, png);
    }

    #[test]
    fn rejects_invalid_specs_traversal_bad_magic_oversized_and_symlinks() {
        assert!(
            SpritePackSpec::parse("[idle]\nfile = \"../x.png\"\nframes = 2\nfps = 8\n")
                .unwrap_err()
                .contains("禁止")
        );
        assert!(
            SpritePackSpec::parse("[idle]\nfile = \"a.png\"\nframes = 0\nfps = 8\n")
                .unwrap_err()
                .contains("frames")
        );
        assert!(
            SpritePackSpec::parse("[idle]\nfile = \"a.png\"\nframes = 2\nfps = 999\n")
                .unwrap_err()
                .contains("fps")
        );
        assert!(
            SpritePackSpec::parse("[BadKey]\nfile = \"a.png\"\nframes = 2\nfps = 8\n")
                .unwrap_err()
                .contains("行为键")
        );

        let fx = fixture();
        let dir = fx.root.join("bad-assets");
        std::fs::create_dir_all(&dir).unwrap();
        // 非 PNG 魔数。
        std::fs::write(dir.join("fake.png"), b"not-a-png-at-all").unwrap();
        let err = read_sprite_png(&dir, "fake.png").unwrap_err().to_string();
        assert!(err.contains("魔数"), "{err}");

        // 超 512 KiB。
        let mut big = minimal_png();
        big.resize(MAX_SPRITE_PNG_BYTES as usize + 1, 0);
        std::fs::write(dir.join("big.png"), big).unwrap();
        let err = read_sprite_png(&dir, "big.png").unwrap_err().to_string();
        assert!(err.contains("超过上限"), "{err}");

        // 路径穿越。
        let err = read_sprite_png(&dir, "../escape.png")
            .unwrap_err()
            .to_string();
        assert!(err.contains("禁止"), "{err}");

        #[cfg(unix)]
        {
            let target = fx.root.join("outside.png");
            std::fs::write(&target, minimal_png()).unwrap();
            std::os::unix::fs::symlink(&target, dir.join("link.png")).unwrap();
            let err = read_sprite_png(&dir, "link.png").unwrap_err().to_string();
            assert!(err.contains("符号链接"), "{err}");
        }
    }
}

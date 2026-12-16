//! 运行时序列帧形象包桥接：将 `whisker-mod` 编排好的 `sprites.toml` 与 PNG 资产解码为 `whisker-render::sprite_pack::SpritePack`。

use whisker_mod::ModHost;
use whisker_render::sprite_pack::{SpritePack, SpriteStrip};

/// 按 `ModHost` 编排顺序加载序列帧形象包；单条 strip 失败仅记非致命告警，全部不可用时返回 `None` 优雅回落矢量骨架。
pub(super) fn load_sprite_pack(host: &ModHost) -> (Option<(String, SpritePack)>, Vec<String>) {
    let mut warnings = Vec::new();
    for (mod_id, spec) in host.sprite_packs() {
        let mut pack = SpritePack::new();
        for (behavior_key, strip_spec) in &spec.strips {
            let bytes = match host.read_sprite_png(&mod_id, &strip_spec.file) {
                Ok(bytes) => bytes,
                Err(error) => {
                    warnings.push(format!(
                        "mod {mod_id} 的序列帧 {behavior_key}（{}）读取失败：{error}",
                        strip_spec.file
                    ));
                    continue;
                }
            };
            let Some(strip_width) = png_ihdr_width(&bytes) else {
                warnings.push(format!(
                    "mod {mod_id} 的序列帧 {behavior_key}（{}）PNG 头不完整，已跳过",
                    strip_spec.file
                ));
                continue;
            };
            if strip_width == 0 || strip_width % strip_spec.frames != 0 {
                warnings.push(format!(
                    "mod {mod_id} 的序列帧 {behavior_key}（{}）宽度 {strip_width} 不能被 frames={} 整除，已跳过",
                    strip_spec.file, strip_spec.frames
                ));
                continue;
            }
            let frame_width = strip_width / strip_spec.frames;
            match SpriteStrip::from_png_bytes(
                &bytes,
                frame_width,
                strip_spec.frames,
                (strip_spec.anchor_x, strip_spec.anchor_y),
            ) {
                Ok(strip) => pack.insert(behavior_key.clone(), strip.with_fps(strip_spec.fps)),
                Err(error) => warnings.push(format!(
                    "mod {mod_id} 的序列帧 {behavior_key}（{}）解码失败：{error}",
                    strip_spec.file
                )),
            }
        }
        if !pack.is_empty() {
            return (Some((mod_id, pack)), warnings);
        }
    }
    (None, warnings)
}

/// 从标准 PNG IHDR 块（字节 12..20）读取图像宽度。
fn png_ihdr_width(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    Some(u32::from_be_bytes([
        bytes[16], bytes[17], bytes[18], bytes[19],
    ]))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use serde_json::json;
    use whisker_mod::{HostFns, ModHost};
    use whisker_render::frame::Frame;

    use super::*;

    fn load_host(root: &std::path::Path) -> ModHost {
        let (host, reports) = ModHost::load(
            root,
            Rc::new(HostFns {
                state: Rc::new(|| json!({})),
                now_ms: Rc::new(|| 0),
            }),
        );
        assert!(reports.iter().all(|r| r.ok), "{reports:?}");
        host
    }

    #[test]
    fn loads_official_pixel_cat_v2_example_and_falls_back_for_uncovered_behaviors() {
        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("repo root");
        let examples_dir = repo_root.join("examples").join("mods");
        let host = load_host(&examples_dir);

        let (loaded, warnings) = load_sprite_pack(&host);
        assert!(warnings.is_empty(), "官方示例不应产生告警：{warnings:?}");
        let (mod_id, pack) = loaded.expect("应成功加载官方 pixel-cat-v2 序列帧包");
        assert_eq!(mod_id, "pixel-cat-v2");
        assert_eq!(pack.get("idle").map(|s| s.fps()), Some(4));

        // 已覆盖的 idle 行为成功绘制非透明像素。
        let mut frame = Frame::empty(64, 64);
        assert!(pack.blit_onto("idle", 0.0, false, &mut frame));
        assert!(
            frame.opaque_bounds().is_some(),
            "idle 帧合成后应含非透明像素"
        );

        // 未覆盖的 sleep 行为返回 false，优雅回落矢量骨架。
        let mut fallback = Frame::empty(64, 64);
        assert!(!pack.blit_onto("sleep", 0.0, false, &mut fallback));
        assert!(fallback.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn corrupted_png_emits_warning_and_falls_back_gracefully() {
        let dir =
            std::env::temp_dir().join(format!("voocat-runtime-bad-sprite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mod_dir = dir.join("broken-sprite");
        std::fs::create_dir_all(mod_dir.join("assets")).unwrap();
        std::fs::write(
            mod_dir.join("mod.toml"),
            "id = \"broken-sprite\"\nname = \"损坏示例\"\nversion = \"0.1.0\"\napi_version = 2\ncapabilities = [\"sprites\"]\n",
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("sprites.toml"),
            "[idle]\nfile = \"assets/bad.png\"\nframes = 2\nfps = 4\n",
        )
        .unwrap();
        // 合法 8 字节 PNG 魔数 + 损坏载荷，验证不 panic 且产生中文告警并优雅回落 None。
        let mut bad = whisker_mod::PNG_MAGIC.to_vec();
        bad.extend_from_slice(&[
            0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 16, 0, 0, 0, 16,
        ]);
        bad.extend_from_slice(b"corrupted-zlib-data");
        std::fs::write(mod_dir.join("assets/bad.png"), bad).unwrap();

        let host = load_host(&dir);
        let (loaded, warnings) = load_sprite_pack(&host);
        assert!(loaded.is_none(), "损坏 PNG 应优雅回落 None");
        assert!(!warnings.is_empty(), "损坏 PNG 应记录非致命告警");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

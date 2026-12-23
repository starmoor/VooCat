//! `sprites` 模块单元测试：覆盖合法序列帧加载、非法规格、路径穿越、魔数校验、超体积与符号链接拦截。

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

#[test]
fn load_optional_returns_none_only_for_missing_file() {
    let fx = fixture();
    let empty_dir = fx.root.join("no-sprites");
    std::fs::create_dir_all(&empty_dir).unwrap();
    assert_eq!(SpritePackSpec::load_optional(&empty_dir).unwrap(), None);

    // 当传入的是普通文件而非目录时，symlink_metadata 返回非 NotFound 错误，不应被吞成 Ok(None)。
    let not_a_dir = fx.root.join("plain-file");
    std::fs::write(&not_a_dir, "hello").unwrap();
    assert!(SpritePackSpec::load_optional(&not_a_dir).is_err());
}

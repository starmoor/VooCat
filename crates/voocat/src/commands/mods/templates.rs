//! `voocat mod init` 脚手架模板：支持 v1 `lua` 与 v2 零 Lua 的 `pools` / `sprites` 模板。

use std::{fs, io, path::Path};

use whisker_render::frame::Frame;

/// 支持生成的 mod 脚手架模板类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Template {
    Lua,
    Pools,
    Sprites,
}

impl Template {
    /// 解析 `--template` 参数；缺省返回 `Lua`，未知模板返回用法错误（退出码 2）。
    pub(super) fn parse(raw: Option<&str>) -> io::Result<Self> {
        match raw {
            None | Some("lua") => Ok(Self::Lua),
            Some("pools") => Ok(Self::Pools),
            Some("sprites") => Ok(Self::Sprites),
            Some(other) => Err(crate::cli::usage(format!(
                "未知 --template：{other}（仅支持 lua、pools、sprites）"
            ))),
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Lua => "lua",
            Self::Pools => "pools",
            Self::Sprites => "sprites",
        }
    }
}

/// 将指定模板写入已准备好的目标目录，并返回相对路径文件清单。
pub(super) fn write(
    template: Template,
    dir: &Path,
    id: &str,
    name: &str,
    author: &str,
) -> io::Result<&'static [&'static str]> {
    match template {
        Template::Lua => write_lua(dir, id, name, author),
        Template::Pools => write_pools(dir, id, name, author),
        Template::Sprites => write_sprites(dir, id, name, author),
    }
}

fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "")
        .replace('\n', "\\n")
}

fn author_line(author: &str) -> String {
    if author.is_empty() {
        String::new()
    } else {
        format!("author = \"{}\"\n", escape_toml(author))
    }
}

fn write_lua(
    dir: &Path,
    id: &str,
    name: &str,
    author: &str,
) -> io::Result<&'static [&'static str]> {
    let manifest = format!(
        "# yaml-language-server / Even Better TOML 可指向仓库 docs/mod.schema.json（或运行 voocat mod schema）\n\
         id = \"{id}\"\n\
         name = \"{name}\"\n\
         version = \"0.1.0\"\n\
         description = \"最小 VooCat mod 模板\"\n\
         author = \"{author}\"\n\
         permissions = [\"speak\", \"state\"]\n\
         \n\
         [budget]\n\
         instructions = 300000\n\
         memory_mb = 4\n",
        name = escape_toml(name),
        author = escape_toml(author),
    );
    let script = format!(
        "-- {id}：VooCat mod 入口脚本。开发完成后可用 `voocat mod check .` 离线检查。\n\
         -- 可用权限：speak / act / reminders / memory / state / assets / appearance\n\
         \n\
         voocat.every(60, function()\n\
             local state = voocat.state()\n\
             if state.presence == \"active\" then\n\
                 voocat.say(\"喵~ {name} 正在值班！\")\n\
             end\n\
         end)\n",
        name = escape_toml(name),
    );
    fs::write(dir.join("mod.toml"), manifest)?;
    fs::write(dir.join("init.lua"), script)?;
    Ok(&["mod.toml", "init.lua"])
}

fn write_pools(
    dir: &Path,
    id: &str,
    name: &str,
    author: &str,
) -> io::Result<&'static [&'static str]> {
    let manifest = format!(
        "# yaml-language-server / Even Better TOML 可指向仓库 docs/mod.schema.json（或运行 voocat mod schema）\n\
         id = \"{id}\"\n\
         name = \"{name}\"\n\
         version = \"0.1.0\"\n\
         description = \"零 Lua 脚本的声明式 v2 台词扩展包\"\n\
         {author_line}\
         api_version = 2\n\
         priority = 10\n\
         load_after = [\"default-lines\"]\n\
         capabilities = [\"pools\"]\n",
        name = escape_toml(name),
        author_line = author_line(author),
    );
    let pools = "# 零 Lua 脚本的声明式 v2 台词包（与 default-lines 叠载）。\n\
                 \n\
                 [petted]\n\
                 mode = \"append\"\n\
                 lines = [\n\
                     \"呼噜……手心暖烘烘的。\",\n\
                     { text = \"尾巴轻轻勾住你指尖。\", weight = 2 },\n\
                 ]\n\
                 \n\
                 [morning]\n\
                 mode = \"append\"\n\
                 lines = [\n\
                     \"早安，新的一天慢慢来。\",\n\
                 ]\n";
    fs::write(dir.join("mod.toml"), manifest)?;
    fs::write(dir.join("pools.toml"), pools)?;
    Ok(&["mod.toml", "pools.toml"])
}

fn write_sprites(
    dir: &Path,
    id: &str,
    name: &str,
    author: &str,
) -> io::Result<&'static [&'static str]> {
    let manifest = format!(
        "# yaml-language-server / Even Better TOML 可指向仓库 docs/mod.schema.json（或运行 voocat mod schema）\n\
         id = \"{id}\"\n\
         name = \"{name}\"\n\
         version = \"0.1.0\"\n\
         description = \"零 Lua 脚本的声明式 v2 PNG 序列帧扩展包\"\n\
         {author_line}\
         api_version = 2\n\
         priority = 10\n\
         capabilities = [\"sprites\"]\n",
        name = escape_toml(name),
        author_line = author_line(author),
    );
    let sprites = "# 零 Lua 脚本的声明式 PNG 序列帧配置：仅覆盖 idle，其余行为自动回落矢量骨架。\n\
                   \n\
                   [idle]\n\
                   file = \"assets/idle.png\"\n\
                   frames = 2\n\
                   fps = 4\n\
                   anchor_x = 0\n\
                   anchor_y = 0\n";
    let assets_dir = dir.join("assets");
    fs::create_dir_all(&assets_dir)?;
    let frame = build_placeholder_cat_strip();
    crate::pngutil::write_png(&frame, &assets_dir.join("idle.png"))?;
    fs::write(dir.join("mod.toml"), manifest)?;
    fs::write(dir.join("sprites.toml"), sprites)?;
    Ok(&["mod.toml", "sprites.toml", "assets/idle.png"])
}

/// 生成 `32×16` 两帧最小像素猫占位横向条带（帧 1 睁眼、帧 2 轻眨眼与微抬身）。
fn build_placeholder_cat_strip() -> Frame {
    const FUR: [u8; 4] = [0xEC, 0x9B, 0x48, 0xFF];
    const CREAM: [u8; 4] = [0xF7, 0xD2, 0xA8, 0xFF];
    const DARK: [u8; 4] = [0x3A, 0x26, 0x1A, 0xFF];
    const PINK: [u8; 4] = [0xE8, 0x8B, 0x9A, 0xFF];
    const FRAME_W: u32 = 16;
    const FRAME_H: u32 = 16;

    let mut frame = Frame::empty(FRAME_W * 2, FRAME_H);
    let put = |f: &mut Frame, x: u32, y: u32, rgba: [u8; 4]| {
        if x < f.width && y < f.height {
            let i = (y as usize * f.width as usize + x as usize) * 4;
            f.rgba[i..i + 4].copy_from_slice(&rgba);
        }
    };
    let fill = |f: &mut Frame, ox: u32, x0: u32, y0: u32, w: u32, h: u32, rgba: [u8; 4]| {
        for dy in 0..h {
            for dx in 0..w {
                put(f, ox + x0 + dx, y0 + dy, rgba);
            }
        }
    };

    for idx in 0..2u32 {
        let ox = idx * FRAME_W;
        let bob = if idx == 1 { 0 } else { 1 };
        // 耳朵与内耳
        fill(&mut frame, ox, 4, 2 + bob, 2, 2, FUR);
        fill(&mut frame, ox, 10, 2 + bob, 2, 2, FUR);
        put(&mut frame, ox + 5, 3 + bob, PINK);
        put(&mut frame, ox + 10, 3 + bob, PINK);
        // 头部与身体
        fill(&mut frame, ox, 3, 4 + bob, 10, 6, FUR);
        fill(&mut frame, ox, 4, 10 + bob, 8, 4, FUR);
        fill(&mut frame, ox, 6, 11 + bob, 4, 2, CREAM);
        // 尾巴（第 2 帧微翘）
        fill(&mut frame, ox, 12, 11 - idx, 2, 2, FUR);
        // 眼睛与鼻尖
        let eye_color = if idx == 1 { FUR } else { DARK };
        put(&mut frame, ox + 5, 6 + bob, eye_color);
        put(&mut frame, ox + 10, 6 + bob, eye_color);
        put(&mut frame, ox + 6, 6 + bob, DARK);
        put(&mut frame, ox + 9, 6 + bob, DARK);
        put(&mut frame, ox + 7, 8 + bob, PINK);
        put(&mut frame, ox + 8, 8 + bob, PINK);
    }
    frame
}

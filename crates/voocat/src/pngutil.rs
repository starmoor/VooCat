//! PNG 输出。tiny-skia 的像素是预乘 alpha，写文件前要还原成普通 alpha，否则抗锯齿边缘发暗。

use std::{io, path::Path};

use tiny_skia::Pixmap;
use whisker_render::frame::Frame;

pub fn write_png(frame: &Frame, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let size = tiny_skia::IntSize::from_wh(frame.width, frame.height)
        .ok_or_else(|| io::Error::other("画面尺寸非法"))?;
    let pixmap = Pixmap::from_vec(frame.rgba.clone(), size)
        .ok_or_else(|| io::Error::other("画面尺寸非法"))?;
    let straight = pixmap.take_demultiplied();
    let pixmap =
        Pixmap::from_vec(straight, size).ok_or_else(|| io::Error::other("画面还原失败"))?;
    let png = pixmap
        .encode_png()
        .map_err(|e| io::Error::other(format!("PNG 编码失败：{e}")))?;
    std::fs::write(path, png)
}

//! PNG 输出：通过 `whisker_render::frame::Frame::encode_png` 还原普通 alpha 并原子落盘。

use std::{io, path::Path};

use whisker_render::frame::Frame;

pub fn write_png(frame: &Frame, path: &Path) -> io::Result<()> {
    let png = frame.encode_png()?;
    crate::settings::atomic_write(path, &png)
}

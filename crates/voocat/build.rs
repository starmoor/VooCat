//! Windows 目标构建脚本：将应用图标以及 ComCtl32 v6 / Per-Monitor V2 DPI 清单嵌入 `voocat.exe`。

use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=voocat.rc");
    println!("cargo:rerun-if-changed=voocat.ico");
    println!("cargo:rerun-if-changed=voocat.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let obj = out_dir.join("voocat_res.o");
    let windres = env::var("WINDRES").unwrap_or_else(|_| {
        let brew = "/opt/homebrew/bin/x86_64-w64-mingw32-windres";
        if PathBuf::from(brew).exists() {
            brew.to_string()
        } else {
            "x86_64-w64-mingw32-windres".to_string()
        }
    });
    let status = Command::new(&windres)
        .args(["voocat.rc", "-O", "coff", "-o"])
        .arg(&obj)
        .status()
        .unwrap_or_else(|e| panic!("无法执行 {windres} 编译 Windows 清单：{e}"));
    assert!(status.success(), "{windres} 编译 voocat.rc 失败：{status}");
    println!("cargo:rustc-link-arg-bin=voocat={}", obj.display());
}

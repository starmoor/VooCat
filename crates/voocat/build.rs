//! Windows 目标构建脚本：将应用图标以及 ComCtl32 v6 / Per-Monitor V2 DPI 清单嵌入 `voocat.exe`。

use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=voocat.rc");
    println!("cargo:rerun-if-changed=voocat.ico");
    println!("cargo:rerun-if-changed=voocat.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("gnu") => compile_gnu(),
        Ok("msvc") => compile_msvc(),
        _ => {}
    }
}

fn compile_gnu() {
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

fn compile_msvc() {
    println!("cargo:rerun-if-env-changed=RC");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let res = out_dir.join("voocat.res");
    let rc = find_msvc_rc().unwrap_or_else(|| {
        panic!(
            "未找到 Windows 资源编译器（rc.exe 或 llvm-rc），无法为 MSVC 构建嵌入 voocat.ico 与 voocat.manifest；请安装 Windows 10/11 SDK、设置 RC 环境变量指向 rc.exe 或 llvm-rc，或改用 x86_64-pc-windows-gnu 目标。"
        )
    });
    let is_llvm_rc = rc
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("llvm-rc"));
    let mut cmd = Command::new(&rc);
    if !is_llvm_rc {
        cmd.arg("/nologo");
    }
    let status = cmd
        .arg("/fo")
        .arg(&res)
        .arg("voocat.rc")
        .status()
        .unwrap_or_else(|e| panic!("无法执行 {} 编译 Windows 清单：{e}", rc.display()));
    assert!(
        status.success(),
        "{} 编译 voocat.rc 失败：{status}",
        rc.display()
    );
    println!("cargo:rustc-link-arg-bin=voocat={}", res.display());
}

fn find_msvc_rc() -> Option<PathBuf> {
    if let Some(raw) = env::var_os("RC")
        && raw.to_str().is_none_or(|s| !s.trim().is_empty())
    {
        return Some(PathBuf::from(raw));
    }
    if let Some(found) = find_in_path(&["rc.exe", "llvm-rc.exe", "llvm-rc"]) {
        return Some(found);
    }
    let arch = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
        "arm64"
    } else {
        "x64"
    };
    find_in_windows_kits(arch)
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    let dirs: Vec<PathBuf> = env::split_paths(&path_var).collect();
    for name in names {
        for dir in &dirs {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_in_windows_kits(arch: &str) -> Option<PathBuf> {
    let mut candidates: Vec<(Option<Vec<u32>>, String, PathBuf)> = Vec::new();
    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(root) = env::var_os(env_key) else {
            continue;
        };
        let bin_dir = PathBuf::from(root)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        let Ok(entries) = fs::read_dir(&bin_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rc = entry.path().join(arch).join("rc.exe");
            if rc.is_file() {
                candidates.push((parse_kit_version(&name), name, rc));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    candidates.into_iter().next().map(|(_, _, path)| path)
}

fn parse_kit_version(name: &str) -> Option<Vec<u32>> {
    let mut parts = Vec::new();
    for seg in name.split('.') {
        parts.push(seg.parse::<u32>().ok()?);
    }
    (!parts.is_empty()).then_some(parts)
}

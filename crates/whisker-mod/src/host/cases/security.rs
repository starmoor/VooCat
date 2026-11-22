//! 宿主的文件安全测试：拒绝符号链接清单/入口脚本与阻塞型命名管道。

#[cfg(unix)]
use super::super::*;
#[cfg(unix)]
use crate::testkit::fixture;

#[cfg(unix)]
#[test]
fn links_as_the_entry_script_or_the_manifest_are_not_followed() {
    use std::os::unix::fs::symlink;
    // macOS 上解压 zip 会保留链接。清单与入口脚本是个链接的话，指到哪就把哪里的内容当 mod 装。
    // 素材早就不跟链接，这里补上同一条规矩。
    let fx = fixture();
    let outside = std::env::temp_dir().join(format!("voocat-mod-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(
        outside.join("mod.toml"),
        "id = \"linked\"\nname = \"linked\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        outside.join("init.lua"),
        "voocat.tool { name = \"x\", description = \"x\", run = function() end }",
    )
    .unwrap();
    let dir = fx.root.join("linked");
    std::fs::create_dir_all(&dir).unwrap();
    symlink(outside.join("mod.toml"), dir.join("mod.toml")).unwrap();
    symlink(outside.join("init.lua"), dir.join("init.lua")).unwrap();
    let err = ModHost::check(&dir).unwrap_err();
    assert!(err.contains("链接") && err.contains("mod.toml"), "{err}");
    let (_, reports) = ModHost::load(&fx.root, crate::testkit::Fixture::plain_host_fns());
    let report = reports.iter().find(|r| r.id == "linked").unwrap();
    assert!(
        !report.ok && report.message.contains("链接"),
        "{}",
        report.message
    );
    // 清单换回普通文件，只剩入口脚本是链接。
    std::fs::remove_file(dir.join("mod.toml")).unwrap();
    std::fs::copy(outside.join("mod.toml"), dir.join("mod.toml")).unwrap();
    let err = ModHost::check(&dir).unwrap_err();
    assert!(err.contains("链接") && err.contains("init.lua"), "{err}");
    let _ = std::fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn a_pipe_as_the_entry_script_is_refused_without_waiting_on_it() {
    // 命名管道当文件去读会一直等写的那一头。装 mod 的那一步从此不回来，主循环跟着停。
    let fx = fixture();
    let dir = fx.add("piped", "", "");
    std::fs::remove_file(dir.join("init.lua")).unwrap();
    // 没有 mkfifo 的机器上没法造管道，这条就不验了。
    let Ok(made) = std::process::Command::new("mkfifo")
        .arg(dir.join("init.lua"))
        .status()
    else {
        return;
    };
    assert!(made.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let path = dir.clone();
    std::thread::spawn(move || {
        let _ = tx.send(ModHost::check(&path));
    });
    let checked = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("装 mod 卡在管道上，没有回来");
    let err = checked.unwrap_err();
    assert!(err.contains("不是一个文件"), "{err}");
}

//! mod 导入导出命令的导出覆盖、非法 id 拒绝、实例通知归类与符号链接拦截测试。

use super::*;

#[test]
fn export_writes_a_zip_that_installs_back() {
    let root = scratch("export");
    let mods = root.join("mods");
    let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
    let installed = install(&mods, &zip, false).unwrap();
    let out = root.join("send.zip");
    let bytes = export_to(&installed.dir, &out, false).unwrap();
    assert!(bytes > 100);
    // 再导一次不盖，要显式允许。
    assert!(
        export_to(&installed.dir, &out, false)
            .unwrap_err()
            .contains("--force")
    );
    // 导出的包能原样装进另一个 mods 目录，内容一样。
    let other = root.join("other");
    let back = install(&other, &fs::read(&out).unwrap(), false).unwrap();
    assert_eq!(names(&back.dir), ["init.lua", "mod.toml"]);
    assert_eq!(
        fs::read_to_string(back.dir.join("init.lua")).unwrap(),
        fs::read_to_string(installed.dir.join("init.lua")).unwrap()
    );
}

#[test]
fn export_needs_force_to_overwrite_even_with_out() {
    let root = scratch("cli-export");
    let mods = root.join("mods");
    let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
    install(&mods, &zip, false).unwrap();
    let opts = |args: &[&str]| crate::cli::Opts::parse(args, &["out"], &["force"]).unwrap();
    let out = root.join("send.zip");
    let shown = out.to_string_lossy().into_owned();
    // --out 说的是放哪，不是同意盖掉。导到同一个地方第二次要 --force。
    export_from(&mods, "night-owl", &opts(&["--out", &shown]), false).unwrap();
    let error = export_from(&mods, "night-owl", &opts(&["--out", &shown]), false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("--force"), "{error}");
    export_from(
        &mods,
        "night-owl",
        &opts(&["--out", &shown, "--force"]),
        false,
    )
    .unwrap();
    // 盘上没有的 id 是运行失败，不是用法错误。
    assert_eq!(
        export_from(&mods, "nope", &opts(&[]), false)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Other
    );
}

#[test]
fn import_takes_the_instance_from_id() {
    let root = scratch("cli-import");
    let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
    let opts = |flags: &[&str]| {
        let mut args = vec!["--id", "cat-no-such-instance"];
        args.extend(flags);
        crate::cli::Opts::parse(&args, &["id"], &["force"]).unwrap()
    };
    // 实例用 --id 选，跟 mod list、status 一个名字。指向没在跑的实例不算错。
    assert_eq!(notify_running(&opts(&[])), Notified::NotRunning);
    let other = root.join("other");
    fs::create_dir_all(&other).unwrap();
    import_into(&other, &zip, &opts(&[]), false).unwrap();
    assert!(other.join("night-owl/init.lua").is_file());
    // 已经装着时不加 --force 报错，加 --force 才换。
    assert_eq!(
        import_into(&other, &zip, &opts(&[]), false)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Other
    );
    import_into(&other, &zip, &opts(&["--force"]), false).unwrap();
    assert_eq!(names(&other), ["night-owl"]);
}

#[test]
fn export_refuses_ids_that_could_crawl_out_of_the_mods_dir() {
    let root = scratch("escape");
    fs::create_dir_all(root.join("mods")).unwrap();
    for id in ["..", "a/b", "C:", ""] {
        let opts = crate::cli::Opts::parse(&["--out", "x.zip"], &["out"], &[]).unwrap();
        let error = export(Some(id), &opts, false).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{id:?}");
    }
    // 没给 id、没给 zip 都是用法错误。
    let opts = crate::cli::Opts::parse(&[], &[], &[]).unwrap();
    assert_eq!(
        export(None, &opts, false).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        import(None, &opts, false).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}

#[test]
fn notify_results_are_spelled_out() {
    let (value, hint) = note_notify(json!({"ok": true}), &Notified::NotRunning);
    assert_eq!(value["notified"], "not_running");
    assert!(hint.contains("下次启动"), "{hint}");
    let (value, hint) = note_notify(
        json!({"ok": true}),
        &Notified::Failed("实例报错：实例正在退出".into()),
    );
    assert_eq!(value["notified"], "failed");
    assert_eq!(value["notify_error"], "实例报错：实例正在退出");
    assert!(hint.contains("重启实例"), "{hint}");
    // 实例连上了却没及时回话：主循环忙着，重载还排在它那里。不该叫人重启，该叫人稍后去看。
    let (value, hint) = note_notify(
        json!({"ok": true}),
        &Notified::NoAnswer("实例 cat-1 在 5s 内没有回应".into()),
    );
    assert_eq!(value["notified"], "failed");
    assert_eq!(value["notify_error"], "实例 cat-1 在 5s 内没有回应");
    assert!(hint.contains("mod list"), "{hint}");
    assert!(!hint.contains("重启"), "{hint}");
    let (_, hint) = note_notify(json!({}), &Notified::Reloaded);
    assert!(hint.contains("重载"), "{hint}");
}

/// 管道那头不回话与回错要走不同的提示：前者重载还排在实例那里，后者才要重启。
#[test]
fn a_busy_loop_is_told_apart_from_a_lost_notification() {
    // 命令行这边先等满：TimedOut。
    let err = io::Error::new(io::ErrorKind::TimedOut, "实例 cat-1 在 5s 内没有回应");
    assert!(matches!(classify(Err(err)), Notified::NoAnswer(_)));
    // 实例的管道线程替主循环回的超时：是一句普通的错，靠那句话认。
    let err = io::Error::other(format!("实例报错：{}", crate::runtime::LOOP_NO_ANSWER));
    assert!(matches!(classify(Err(err)), Notified::NoAnswer(_)));
    // 别的错是真没通知到，比如实例正在退出。
    let err = io::Error::other("实例报错：实例正在退出");
    assert!(matches!(classify(Err(err)), Notified::Failed(_)));
    // 管道不在是没在跑。
    let err = io::Error::new(io::ErrorKind::NotFound, "找不到管道");
    assert_eq!(classify(Err(err)), Notified::NotRunning);
}

#[cfg(unix)]
#[test]
fn export_from_rejects_top_level_symlink_dir() {
    let base = std::env::temp_dir().join(format!("voocat-pack-sym-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let mods = base.join("mods");
    let target = base.join("outside");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("mod.toml"), "id = \"sym\"\n").unwrap();
    std::os::unix::fs::symlink(&target, mods.join("sym")).unwrap();
    let opts = crate::cli::Opts::parse(&[], &[], &[]).unwrap();
    let err = export_from(&mods, "sym", &opts, true).unwrap_err();
    assert!(err.to_string().contains("不是一个 mod 目录"), "{err}");
    let _ = std::fs::remove_dir_all(&base);
}

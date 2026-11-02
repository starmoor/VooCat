//! mod 导入导出命令的单元测试，覆盖并发锁、回滚、覆盖与通知归类。

use super::*;

fn scratch(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-install-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

/// 一个套着文件夹的 mod 包，文件夹名故意不等于 id。
fn wrapped_zip(root: &Path, init: &str, extra: &str) -> Vec<u8> {
    mod_zip(root, "night-owl", init, extra)
}

/// 一个套着文件夹的 mod 包，id 由清单定。
fn mod_zip(root: &Path, id: &str, init: &str, extra: &str) -> Vec<u8> {
    let src = root.join("src");
    write(
        &src.join("download-main/mod.toml"),
        &format!(
            "id = \"{id}\"\nname = \"夜猫子\"\nversion = \"0.2.0\"\npermissions = [\"speak\"]\n"
        ),
    );
    write(&src.join("download-main/init.lua"), init);
    write(&src.join("readme.txt"), extra);
    pack::pack_dir(&src, PackLimits::default()).unwrap()
}

const FINE_INIT: &str = "voocat.on(\"signal\", function() end)";

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn a_wrapped_zip_lands_under_its_id() {
    let root = scratch("wrapped");
    let mods = root.join("mods");
    let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "说明");
    let installed = install(&mods, &zip, false).unwrap();
    assert_eq!(installed.id, "night-owl");
    assert_eq!(installed.name, "夜猫子");
    assert_eq!(installed.version, "0.2.0");
    // 文件夹叫 download-main，装进去后目录名是 id；暂存目录用完就删。
    assert_eq!(names(&mods), ["night-owl"]);
    assert_eq!(names(&mods.join("night-owl")), ["init.lua", "mod.toml"]);
}

#[test]
fn an_existing_mod_is_replaced_only_with_force() {
    let root = scratch("replace");
    let mods = root.join("mods");
    let good = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
    let installed = install(&mods, &good, false).unwrap();
    assert!(installed.dir.is_dir());
    write(&mods.join("night-owl/stale.txt"), "上一版的文件");
    let again = wrapped_zip(
        &root,
        "voocat.tool { name = \"x\", description = \"d\", run = function() end }",
        "v2",
    );
    assert!(
        install(&mods, &again, false)
            .unwrap_err()
            .contains("--force")
    );
    assert!(
        mods.join("night-owl/stale.txt").is_file(),
        "没加 --force 不该动旧的"
    );
    let replaced = install(&mods, &again, true).unwrap();
    assert_eq!(replaced.version, "0.2.0");
    // 换掉是整个目录换，上一版多出来的文件不留下。
    assert_eq!(names(&replaced.dir), ["init.lua", "mod.toml"]);
    assert_eq!(names(&mods), ["night-owl"]);
}

#[test]
fn a_broken_package_is_taken_back_and_the_old_mod_survives() {
    let root = scratch("broken");
    let mods = root.join("mods");
    let good = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
    install(&mods, &good, false).unwrap();
    let before = fs::read_to_string(mods.join("night-owl/init.lua")).unwrap();
    // 装到没有旧版的目录里：撤回后 mods 目录里什么都不留。
    let fresh = root.join("fresh");
    let bad = wrapped_zip(&root, "this is not lua", "坏包");
    let error = install(&fresh, &bad, false).unwrap_err();
    assert!(
        error.contains("装不上") && error.contains("撤回"),
        "{error}"
    );
    assert!(names(&fresh).is_empty(), "{:?}", names(&fresh));
    // 强行换掉好的：坏的撤回，好的原样在。
    let error = install(&mods, &bad, true).unwrap_err();
    assert!(error.contains("撤回"), "{error}");
    assert_eq!(
        fs::read_to_string(mods.join("night-owl/init.lua")).unwrap(),
        before
    );
    assert_eq!(names(&mods), ["night-owl"], "换下来的旧版不该留在目录里");
}

#[test]
fn a_replaced_dir_left_by_an_interrupted_import_is_put_back() {
    let root = scratch("interrupted");
    let mods = root.join("mods");
    // 上次换到一半进程没了：旧版在换下来的目录里，原位空着。
    write(
        &mods.join(".replaced-night-owl-999/mod.toml"),
        "id = \"night-owl\"\n",
    );
    write(&mods.join(".staging-777/junk"), "x");
    let zip = wrapped_zip(&root, FINE_INIT, "v2");
    install(&mods, &zip, false).unwrap_err();
    // 旧版回到了原位，所以这次不加 --force 装不上；它还在。
    assert!(mods.join("night-owl/mod.toml").is_file());
    assert!(!mods.join(".replaced-night-owl-999").exists());
    // 别的进程留下的暂存目录清掉了，锁用完也放掉。
    assert!(!mods.join(".staging-777").exists());
    assert!(!mods.join(".import.lock").exists());
    // 加上 --force 才换掉。
    install(&mods, &zip, true).unwrap();
    assert!(
        fs::read_to_string(mods.join("night-owl/init.lua"))
            .unwrap()
            .contains("voocat.on")
    );
}

#[test]
fn a_replaced_dir_belongs_to_its_own_id_only() {
    let root = scratch("replaced-ids");
    let mods = root.join("mods");
    // 上次换 night-owl-2 到一半进程没了，它的旧版躺在换下来的目录里。
    // id 里带连字符，这个名字正好以 night-owl 的前缀开头。
    write(
        &mods.join(".replaced-night-owl-2-999/mod.toml"),
        "id = \"night-owl-2\"\n",
    );
    write(&mods.join(".replaced-night-owl-2-999/init.lua"), "-- 旧版");
    let owl = mod_zip(&root, "night-owl", FINE_INIT, "v1");
    install(&mods, &owl, false).unwrap();
    // 不是它的旧版：没被放回 night-owl 的原位，也没被当成多余的删掉。
    assert!(mods.join(".replaced-night-owl-2-999/init.lua").is_file());
    assert_eq!(names(&mods), [".replaced-night-owl-2-999", "night-owl"]);
    assert!(
        fs::read_to_string(mods.join("night-owl/init.lua"))
            .unwrap()
            .contains("voocat.on")
    );
    // 换掉 night-owl 时照样不动它。
    install(&mods, &owl, true).unwrap();
    assert!(mods.join(".replaced-night-owl-2-999/init.lua").is_file());
    // 轮到 night-owl-2 自己：旧版放回原位，不加 --force 就装不上。
    let owl2 = mod_zip(&root, "night-owl-2", FINE_INIT, "v1");
    assert!(
        install(&mods, &owl2, false)
            .unwrap_err()
            .contains("--force")
    );
    assert_eq!(
        fs::read_to_string(mods.join("night-owl-2/init.lua")).unwrap(),
        "-- 旧版"
    );
    assert!(!mods.join(".replaced-night-owl-2-999").exists());
}

#[test]
fn two_imports_of_one_id_end_in_one_consistent_version() {
    let root = scratch("concurrent");
    let mods = root.join("mods");
    install(&mods, &wrapped_zip(&root, FINE_INIT, "v1"), false).unwrap();
    // 一个好包、一个坏包同时换同一个 mod。没有锁的话两边各挪各的：坏的那边验不过要撤回，
    // 旧版可能刚好被好的那边当成多余的删掉，或者坏的留在原位。
    let good = mod_zip(&root, "night-owl", FINE_INIT, "v2");
    let bad = mod_zip(&root, "night-owl", "this is not lua", "坏包");
    let race = |zip: Vec<u8>| {
        let mods = mods.clone();
        std::thread::spawn(move || install(&mods, &zip, true).map(|_| ()))
    };
    let good = race(good);
    let bad = race(bad).join().unwrap();
    let good = good.join().unwrap();
    assert!(bad.is_err(), "坏包不该装上");
    assert!(good.is_ok(), "{good:?}");
    // 留下的是好的那一版，目录里没有换下来的、暂存的、锁的残留。
    assert_eq!(names(&mods), ["night-owl"]);
    assert!(
        fs::read_to_string(mods.join("night-owl/init.lua"))
            .unwrap()
            .contains("voocat.on")
    );
}

#[test]
fn a_lock_left_by_a_dead_import_does_not_block_the_next_one() {
    let root = scratch("stale-lock");
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();
    let lock = mods.join(".import.lock");
    // 拿着锁的进程死在导入途中，锁文件放够久了。
    fs::write(&lock, "123 0").unwrap();
    let file = fs::OpenOptions::new().write(true).open(&lock).unwrap();
    file.set_modified(
        std::time::SystemTime::now() - crate::reminders::LOCK_STALE_AFTER - Duration::from_secs(1),
    )
    .unwrap();
    drop(file);
    install(&mods, &wrapped_zip(&root, FINE_INIT, "v1"), false).unwrap();
    assert!(!lock.exists());
    assert_eq!(names(&mods), ["night-owl"]);
}

#[test]
fn take_back_names_what_it_could_not_undo() {
    let root = scratch("take-back");
    // 撤回的两步都没办成：报出去的话要点名哪一份还在哪，不能还是一句“已经撤回”。
    let left = take_back(
        &root.join("night-owl"),
        &root.join("rejected"),
        Some(&root.join(".replaced-night-owl-9")),
    );
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].contains("装不上的新版还在"), "{left:?}");
    assert!(
        left[1].contains("旧版还在") && left[1].contains("改回"),
        "{left:?}"
    );
    // 两步都办成时什么都不留。
    let dir = root.join("mods");
    fs::create_dir_all(dir.join("night-owl")).unwrap();
    fs::create_dir_all(dir.join(".replaced-night-owl-9")).unwrap();
    fs::create_dir_all(dir.join("staging")).unwrap();
    write(
        &dir.join(".replaced-night-owl-9/mod.toml"),
        "id = \"night-owl\"\n",
    );
    assert!(
        take_back(
            &dir.join("night-owl"),
            &dir.join("staging/rejected"),
            Some(&dir.join(".replaced-night-owl-9")),
        )
        .is_empty()
    );
    assert!(dir.join("staging/rejected").is_dir());
    assert!(dir.join("night-owl/mod.toml").is_file());
    assert!(!dir.join(".replaced-night-owl-9").exists());
}

#[test]
fn an_import_that_cannot_get_the_lock_says_so() {
    let root = scratch("busy-lock");
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();
    // 另一个导入正拿着锁：等不到就报出来，不动盘上的东西。
    fs::write(mods.join(".import.lock"), "123 0").unwrap();
    let zip = wrapped_zip(&root, FINE_INIT, "v1");
    let error = install_waiting(&mods, &zip, false, Duration::from_millis(100)).unwrap_err();
    assert!(error.contains("mod import"), "{error}");
    assert_eq!(names(&mods), [".import.lock"]);
    assert!(mods.join(".import.lock").is_file(), "别人的锁不能删");
}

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

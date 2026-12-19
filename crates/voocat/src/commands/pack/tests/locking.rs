//! mod 导入并发互斥锁、陈旧锁清理与撤回报错单元测试。

use super::*;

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

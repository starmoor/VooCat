//! 目录解析优先级、指针文件校验与只读回退单元测试。

use super::*;

#[test]
fn env_override_wins() {
    let d = AppDirs {
        home: PathBuf::from("/tmp/voocat-test"),
    };
    assert_eq!(
        d.config_file(),
        PathBuf::from("/tmp/voocat-test/config/config.toml")
    );
    assert_eq!(
        d.instance_dir("cat-1"),
        PathBuf::from("/tmp/voocat-test/instances/cat-1")
    );
    assert_eq!(d.fonts_dir(), PathBuf::from("/tmp/voocat-test/fonts"));
}

#[test]
fn id_safety() {
    assert!(is_safe_id("cat-1"));
    assert!(is_safe_id("a"));
    assert!(!is_safe_id(""));
    assert!(!is_safe_id("../x"));
    assert!(!is_safe_id("Cat"));
    assert!(!is_safe_id("a b"));
}

#[test]
fn legacy_and_env_priority() {
    let some = |s: &str| Some(OsString::from(s));
    let env = AppDirs::resolve_with(
        some("/tmp/v"),
        None,
        some("/tmp/appdata"),
        some("/tmp/home"),
        |_| true,
    )
    .unwrap();
    assert_eq!(env.source, DataDirSource::Env);
    assert_eq!(env.dirs.home, PathBuf::from("/tmp/v"));

    let appdata =
        AppDirs::resolve_with(None, None, some("/tmp/appdata"), some("/tmp/home"), |_| {
            false
        })
        .unwrap();
    assert_eq!(appdata.source, DataDirSource::LegacyFallback);
    assert_eq!(appdata.dirs.home, PathBuf::from("/tmp/appdata/VooCat"));

    let home = AppDirs::resolve_with(some("  \t "), None, some(" "), some(" /tmp/home "), |_| {
        false
    })
    .unwrap();
    assert_eq!(home.source, DataDirSource::LegacyFallback);
    assert_eq!(home.dirs.home, PathBuf::from("/tmp/home/.voocat"));
    assert!(AppDirs::resolve_with(some("  "), None, None, None, |_| false).is_err());
}

#[test]
fn pointer_parsing_rules() {
    let exe = Path::new("/tmp/app");
    assert_eq!(parse_pointer_text("   \r\n ", exe).unwrap(), None);
    assert_eq!(
        parse_pointer_text("\u{feff}  custom/data \n", exe).unwrap(),
        Some(PathBuf::from("/tmp/app/custom/data"))
    );
    assert_eq!(
        parse_pointer_text("/var/voocat\r\n", exe).unwrap(),
        Some(PathBuf::from("/var/voocat"))
    );
    assert!(parse_pointer_text("line1\nline2", exe).is_err());
    assert!(parse_pointer_text("bad\0path", exe).is_err());
    for bad in ["\\foo", "\\", "C:foo", "D:", "c:rel/dir"] {
        assert!(parse_pointer_text(bad, exe).is_err(), "{bad}");
    }
    for ok in [
        "C:\\data",
        "C:/data",
        "\\\\server\\share\\data",
        "\\\\?\\C:\\data",
    ] {
        assert_eq!(windows_ambiguous_path_reason(ok), None, "{ok}");
    }
}

#[test]
fn resolve_pointer_portable_and_readonly_fallback() {
    static CNT: AtomicU64 = AtomicU64::new(0);
    let root = env::temp_dir().join(format!(
        "voocat-paths-{}-{}",
        std::process::id(),
        CNT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let exe = root.join("bin");
    let appdata = root.join("appdata");
    fs::create_dir_all(&exe).unwrap();
    fs::create_dir_all(&appdata).unwrap();
    let ad = Some(appdata.clone().into_os_string());

    // 1. 默认程序旁 data/（可写，且不提前建目录）。
    let r = AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
    assert_eq!(r.source, DataDirSource::Portable);
    assert_eq!(r.dirs.home, exe.join("data"));
    assert!(!exe.join("data").exists());
    assert!(r.notes.is_empty());

    // 2. 指针文件优先于 data/（支持相对路径与尚未创建的子目录）。
    let ptr = AppDirs::pointer_file_path(&exe);
    fs::write(&ptr, "  ../store/sub \n").unwrap();
    let r = AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
    assert_eq!(r.source, DataDirSource::PointerFile);
    assert_eq!(r.dirs.home, exe.join("../store/sub"));
    assert!(r.pointer_present);

    // 3. 指针文件无效（多行或指向普通文件）时忽略并留提示，回落 data/ 且标记 pointer_present。
    fs::write(&ptr, "a\nb").unwrap();
    let r = AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
    assert_eq!(r.source, DataDirSource::Portable);
    assert!(r.pointer_present);
    assert!(!r.notes.is_empty());

    let blocker = root.join("file.txt");
    fs::write(&blocker, "x").unwrap();
    fs::write(&ptr, blocker.to_string_lossy().as_bytes()).unwrap();
    let r = AppDirs::resolve_with(None, Some(&exe), ad.clone(), None, probe_dir_writable).unwrap();
    assert_eq!(r.source, DataDirSource::Portable);
    assert!(r.pointer_present);
    assert!(!r.notes.is_empty());

    // 4. 程序目录不可写时回退旧默认用户目录。
    let _ = fs::remove_file(&ptr);
    let r = AppDirs::resolve_with(None, Some(&exe), ad, None, |_| false).unwrap();
    assert_eq!(r.source, DataDirSource::LegacyFallback);
    assert_eq!(r.dirs.home, appdata.join("VooCat"));
    assert!(!r.notes.is_empty());

    let _ = fs::remove_dir_all(&root);
}

//! 手动定时提醒解析、格式化、上限约束、7 天清理与跨进程原子读写单元测试。

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("voocat-reminders-{tag}-{}", std::process::id()))
}

fn entry(id: &str, text: &str) -> ReminderEntry {
    ReminderEntry::new_interval(id.into(), text.into(), 3_600_000, None, None)
}

#[test]
fn durations() {
    assert_eq!(parse_duration("45m"), Some(45 * 60_000));
    assert_eq!(parse_duration("2h"), Some(120 * 60_000));
    assert_eq!(parse_duration("90"), Some(90 * 60_000));
    assert_eq!(parse_duration("1h30m"), Some(90 * 60_000));
    assert_eq!(parse_duration(" 1H30M "), Some(90 * 60_000));
    assert_eq!(parse_duration("0"), None);
    // 缺数字、小数、带正负号、中间夹空格都不认，不猜用户的意思。
    assert_eq!(
        (
            parse_duration("abc"),
            parse_duration("1x"),
            parse_duration("m"),
            parse_duration("h30"),
            parse_duration("1.5h"),
            parse_duration("+45m"),
            parse_duration("1h 30m"),
            parse_duration("1h30"),
            parse_duration("45mm"),
        ),
        (None, None, None, None, None, None, None, None, None)
    );
    // 合法超大段累加不会 panic 溢出（检查 saturating/checked 路径）。
    assert_eq!(parse_duration("100001m"), None);
}

#[test]
fn clocks() {
    assert_eq!(parse_clock("9:00"), Some(9 * 3600));
    assert_eq!(parse_clock("09:30"), Some(9 * 3600 + 1800));
    assert_eq!(parse_clock(" 9:0 "), Some(9 * 3600));
    assert_eq!(parse_clock("24:00"), None);
    assert_eq!(parse_clock("9:60"), None);
    assert_eq!(parse_clock("nine"), None);
    // 缺小时、缺分钟、多一段都不认。
    assert_eq!(
        (parse_clock("9"), parse_clock(":30"), parse_clock("9:00:00")),
        (None, None, None)
    );
}

#[test]
fn bad_clock_in_the_file_is_reported_not_zeroed() {
    let path = temp_dir("bad").with_extension("json");
    let _ = std::fs::remove_file(&path);
    std::fs::write(
        &path,
        r#"[{"id":"r7","text":"站起来","every_ms":3600000,"from":"9h00","to":null}]"#,
    )
    .unwrap();
    let err = load(&path).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(
        err.to_string().contains("r7") && err.to_string().contains("9h00"),
        "{err}"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn zero_interval_in_the_file_is_reported() {
    let path = temp_dir("zero").with_extension("json");
    let _ = std::fs::remove_file(&path);
    // 手改成零间隔：不拦的话这条提醒每个冷静期一到就响，后面的喝水提醒永远排不上。
    std::fs::write(
        &path,
        r#"[{"id":"r7","text":"站起来","every_ms":0,"from":null,"to":null}]"#,
    )
    .unwrap();
    let err = load(&path).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(
        err.to_string().contains("r7") && err.to_string().contains("every_ms"),
        "{err}"
    );
    // 正常间隔的不受影响。
    std::fs::write(
        &path,
        r#"[{"id":"r7","text":"站起来","every_ms":60000,"from":null,"to":null}]"#,
    )
    .unwrap();
    assert_eq!(load(&path).unwrap().len(), 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn entries_round_trip() {
    let dir = temp_dir("roundtrip");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    assert!(load(&path).unwrap().is_empty());
    let entries = vec![ReminderEntry::new_interval(
        "r1".into(),
        "看看远处".into(),
        3_600_000,
        Some("9:00".into()),
        Some("18:00".into()),
    )];
    update(&path, |list| {
        list.extend(entries.iter().cloned());
        Ok(())
    })
    .unwrap();
    assert_eq!(load(&path).unwrap(), entries);
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("last_fired_ms"), "空状态字段不应写出");
    assert!(!raw.contains("done_at_ms"), "空状态字段不应写出");
    let reminder = entries[0].to_reminder();
    assert_eq!(
        (reminder.from_secs, reminder.to_secs),
        (9 * 3600, 18 * 3600)
    );
    // 什么都没改就不写盘，文件的修改时刻不变。
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    update(&path, |_| Ok(())).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        before
    );
    // 改动函数报错时什么都不写，错误原样带出去，锁也放掉。
    let err = update(&path, |_| Err::<(), _>(io::Error::other("不想改"))).unwrap_err();
    assert_eq!(err.to_string(), "不想改");
    assert_eq!(load(&path).unwrap(), entries);
    assert!(!path.with_extension("lock").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prune_done_once_backfills_legacy_and_removes_after_7_days() {
    let now = 10 * 86_400_000;
    let mut legacy =
        ReminderEntry::new_once("r-legacy".into(), "旧".into(), 1000, "10:00".into(), true);
    let mut fresh =
        ReminderEntry::new_once("r-fresh".into(), "新".into(), 1000, "10:00".into(), true);
    fresh.done_at_ms = Some(now - 6 * 86_400_000);
    let mut old = ReminderEntry::new_once("r-old".into(), "老".into(), 1000, "10:00".into(), true);
    old.done_at_ms = Some(now - DONE_ONCE_RETENTION_MS);
    let active =
        ReminderEntry::new_once("r-open".into(), "未完".into(), 1000, "10:00".into(), false);

    let mut entries = vec![legacy.clone(), fresh, old, active];
    assert!(prune_done_once(&mut entries, now));
    assert_eq!(entries.len(), 3, "超过 7 天的 once:done 应被清理");
    let backfilled = entries.iter().find(|e| e.id == "r-legacy").unwrap();
    assert_eq!(
        backfilled.done_at_ms,
        Some(now),
        "旧版缺少 done_at_ms 应回填暂留"
    );
    assert!(entries.iter().any(|e| e.id == "r-fresh"));
    assert!(entries.iter().any(|e| e.id == "r-open"));
    legacy.done_at_ms = Some(now);
    assert!(!prune_done_once(&mut entries, now));
}

#[test]
fn parse_and_format_local_day_round_trip() {
    let day = LocalDay(20_261_218);
    let s = format_local_day(day);
    assert_eq!(s, "2026-12-18");
    assert_eq!(parse_local_day(&s), Some(day));
    assert_eq!(parse_local_day("2026-13-01"), None);
    assert_eq!(parse_local_day("bad"), None);
}

#[test]
fn concurrent_writers_each_keep_their_entry() {
    let dir = temp_dir("lock");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    let mut writers = Vec::new();
    for i in 0..6 {
        let path = path.clone();
        writers.push(thread::spawn(move || {
            update(&path, |entries| {
                // 改的时候歇一会儿，把持锁的窗口拉长。没有锁的话，后写的必然盖掉先写的。
                thread::sleep(Duration::from_millis(30));
                entries.push(entry(&format!("r{i}"), "喝水"));
                Ok(())
            })
        }));
    }
    for writer in writers {
        writer.join().unwrap().unwrap();
    }
    let mut ids: Vec<String> = load(&path).unwrap().into_iter().map(|e| e.id).collect();
    ids.sort();
    assert_eq!(ids, ["r0", "r1", "r2", "r3", "r4", "r5"]);
    // 锁用完就放，不留文件。
    assert!(!path.with_extension("lock").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_lock_is_cleared_and_a_fresh_one_is_not() {
    let dir = temp_dir("stale");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    let lock = path.with_extension("lock");
    // 拿着锁的进程死掉后会留下文件。放够久的当成死的清掉，不让它一直拦着。
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&lock, "123 0").unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&lock).unwrap();
    file.set_modified(SystemTime::now() - LOCK_STALE_AFTER - Duration::from_secs(1))
        .unwrap();
    drop(file);
    update(&path, |entries| {
        entries.push(entry("r1", "喝水"));
        Ok(())
    })
    .unwrap();
    assert_eq!(load(&path).unwrap().len(), 1);
    // 刚建的锁是有人正拿着：等不到就报错，不硬闯，锁文件原样留着。
    std::fs::write(&lock, "123 0").unwrap();
    let err = acquire_lock(&path, Duration::from_millis(100)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
    assert!(err.to_string().contains("被别的进程占着"), "{err}");
    assert!(lock.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn text_becomes_one_clean_line() {
    assert_eq!(
        clean_text("  起来\r\n喝水\t 顺便走走 "),
        "起来 喝水 顺便走走"
    );
    // 退格键、换行转义不了终端：控制字符整个去掉，剩下的照留。
    assert_eq!(clean_text("看\u{1b}[31m远处\u{7f}\u{8}"), "看[31m远处");
    assert_eq!(clean_text("记\u{200B}\u{202E}得"), "记得");
    assert_eq!(clean_text(" \n\u{1} "), "");
    // 波斯语与表情里的连写符是要用的，留着。
    assert_eq!(clean_text("می\u{200C}روم"), "می\u{200C}روم");
    assert_eq!(
        clamp_text(&"长".repeat(MAX_TEXT_CHARS + 50))
            .chars()
            .count(),
        MAX_TEXT_CHARS
    );
}

#[test]
fn whatever_goes_to_disk_is_cleaned() {
    // 大模型给的与手改文件里的都从 write 过一遍，坏字符与超长的话不落盘。
    let dir = temp_dir("clean");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("reminders.json");
    let long = "长".repeat(MAX_TEXT_CHARS + 50);
    update(&path, |entries| {
        entries.push(entry("r1", &long));
        entries.push(entry("r2", "看\ndrink\n远处\u{1}"));
        Ok(())
    })
    .unwrap();
    let entries = load(&path).unwrap();
    assert_eq!(entries[0].text.chars().count(), MAX_TEXT_CHARS);
    assert_eq!(entries[1].text, "看 drink 远处");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fresh_ids_skip_taken_ones() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() % 100_000)
        .unwrap_or(0);
    // 调用前后可能跨过一秒，两个时间戳的编号都先占上。
    let mut entries = Vec::new();
    for s in [stamp, (stamp + 1) % 100_000] {
        entries.push(entry(&format!("r{s}"), "a"));
        entries.push(entry(&format!("r{s}-1"), "b"));
    }
    let id = fresh_id(&entries);
    assert!(id.ends_with("-2"), "{id}");
    // 表里没有撞的就直接用时间戳，不带序号。
    let plain = fresh_id(&[]);
    assert!(plain.starts_with('r') && !plain.contains('-'), "{plain}");
}

#[test]
fn the_table_refuses_to_grow_past_the_cap() {
    let dir = std::env::temp_dir().join(format!("voocat-rem-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("reminders.json");
    let filled: Vec<ReminderEntry> = (0..MAX_REMINDERS)
        .map(|index| entry(&format!("r{index}"), "a"))
        .collect();
    write(&path, &filled).unwrap();
    // 满了再加就报错，盘上的表原样留着。命令行加大模型加都走这一条路。
    let err = update(&path, |entries| {
        entries.push(entry("r-new", "b"));
        Ok(())
    })
    .unwrap_err();
    assert!(err.to_string().contains("最多"), "{err}");
    assert_eq!(load(&path).unwrap().len(), MAX_REMINDERS, "满了就不写盘");
    // 删一条再加就行。
    update(&path, |entries| {
        entries.pop();
        Ok(())
    })
    .unwrap();
    update(&path, |entries| {
        entries.push(entry("r-new", "b"));
        Ok(())
    })
    .unwrap();
    assert_eq!(load(&path).unwrap().len(), MAX_REMINDERS);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_rejects_half_open_time_window() {
    let path = temp_dir("half_window").with_extension("json");
    let _ = std::fs::remove_file(&path);
    let only_from = r#"[{"id":"r1","text":"hi","every_ms":60000,"from":"09:00","to":null}]"#;
    std::fs::write(&path, only_from).unwrap();
    assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let only_to = r#"[{"id":"r2","text":"hi","every_ms":60000,"from":null,"to":"18:00"}]"#;
    std::fs::write(&path, only_to).unwrap();
    assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn legacy_json_compat_and_default_fields_omitted() {
    let legacy = r#"{"id":"r1","text":"喝水","every_ms":60000,"from":null,"to":null}"#;
    let parsed: ReminderEntry = serde_json::from_str(legacy).unwrap();
    assert!(parsed.enabled);
    assert_eq!(parsed.weekdays, None);
    let dumped = serde_json::to_string(&parsed).unwrap();
    assert!(!dumped.contains("enabled"), "默认 true 应省略：{dumped}");
    assert!(!dumped.contains("weekdays"), "空 weekdays 应省略：{dumped}");

    let mut custom = ReminderEntry::new_daily("r2".into(), "晨会".into(), "09:30".into())
        .with_weekdays(Some(vec![5, 1, 3, 1, 0, 9]));
    custom.enabled = false;
    custom.snooze_until_ms = Some(1_800_000_000_000);
    let raw = serde_json::to_string(&custom).unwrap();
    assert!(raw.contains("\"enabled\":false"), "{raw}");
    assert!(raw.contains("\"weekdays\":[1,3,5]"), "{raw}");
    let core = custom.to_reminder();
    assert!(!core.enabled);
    assert_eq!(core.weekdays, Some(0b001_0101));
    assert_eq!(core.snooze_until_ms, Some(1_800_000_000_000));
}

#[test]
fn weekdays_normalize_parse_and_format() {
    assert_eq!(normalize_weekdays(&[]), None);
    assert_eq!(normalize_weekdays(&[0, 8, 9]), None);
    assert_eq!(normalize_weekdays(&[5, 2, 5, 1]), Some(vec![1, 2, 5]));
    assert_eq!(
        normalize_weekdays(&[7, 6, 5, 4, 3, 2, 1]),
        Some(vec![1, 2, 3, 4, 5, 6, 7])
    );

    assert_eq!(parse_weekdays("weekdays").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("workdays").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("工作日").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("weekend").unwrap(), vec![6, 7]);
    assert_eq!(parse_weekdays("周末").unwrap(), vec![6, 7]);
    assert_eq!(parse_weekdays("daily").unwrap(), Vec::<u8>::new());
    assert_eq!(parse_weekdays("每天").unwrap(), Vec::<u8>::new());
    assert_eq!(parse_weekdays("1,3,5").unwrap(), vec![1, 3, 5]);
    assert_eq!(parse_weekdays("Mon,Wed,Fri").unwrap(), vec![1, 3, 5]);
    assert_eq!(parse_weekdays("mon-fri").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(parse_weekdays("1-5,7").unwrap(), vec![1, 2, 3, 4, 5, 7]);
    for bad in ["", "  ", "0", "8", "5-1", "1,,3", "1-3-5", "funday"] {
        assert!(parse_weekdays(bad).is_err(), "应拒绝：{bad}");
    }

    assert_eq!(format_weekdays(&[]), "每天");
    assert_eq!(format_weekdays(&[1, 2, 3, 4, 5, 6, 7]), "每天");
    assert_eq!(format_weekdays(&[1, 2, 3, 4, 5]), "工作日");
    assert_eq!(format_weekdays(&[6, 7]), "周末");
    assert_eq!(format_weekdays(&[5, 1, 3]), "周一、三、五");
}

#[test]
fn format_once_label_handles_today_tomorrow_same_year_and_cross_year() {
    let offset = 8 * 3600;
    // 2026-12-18 10:00:00 +08:00 = 2026-12-18 02:00:00 UTC。
    let day_2026_12_18 = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let ms = |days: u64, h: u64, m: u64| ((days * 86_400 + h * 3600 + m * 60) - 8 * 3600) * 1_000;
    let now = ms(day_2026_12_18, 10, 0);
    assert_eq!(
        format_once_label(ms(day_2026_12_18, 14, 30), now, offset),
        "今天 14:30"
    );
    assert_eq!(
        format_once_label(ms(day_2026_12_18 + 1, 9, 5), now, offset),
        "明天 09:05"
    );
    assert_eq!(
        format_once_label(ms(day_2026_12_18 - 1, 20, 0), now, offset),
        "12-17 20:00"
    );
    assert_eq!(
        format_once_label(ms(day_2026_12_18 + 5, 18, 0), now, offset),
        "12-23 18:00"
    );
    let day_2027_01_05 = whisker_core::time::days_from_civil(2027, 1, 5) as u64;
    assert_eq!(
        format_once_label(ms(day_2027_01_05, 8, 15), now, offset),
        "2027-01-05 08:15"
    );
    // 12-31 看 01-01 仍是「明天」。
    let day_2026_12_31 = whisker_core::time::days_from_civil(2026, 12, 31) as u64;
    assert_eq!(
        format_once_label(
            ms(day_2026_12_31 + 1, 0, 30),
            ms(day_2026_12_31, 23, 0),
            offset
        ),
        "明天 00:30"
    );
}

#[test]
fn view_window_at_formats_once_dynamically_and_preserves_other_modes() {
    let offset = 8 * 3600;
    let day = whisker_core::time::days_from_civil(2026, 12, 18) as u64;
    let ms = |d: u64, h: u64, m: u64| ((d * 86_400 + h * 3600 + m * 60) - 8 * 3600) * 1_000;
    let now = ms(day, 10, 0);

    let today = ReminderEntry::new_once(
        "o1".into(),
        "开会".into(),
        ms(day, 14, 30),
        "旧".into(),
        false,
    );
    assert_eq!(
        today.view_window_at(now, offset).as_deref(),
        Some("once:今天 14:30")
    );

    let tomorrow = ReminderEntry::new_once(
        "o2".into(),
        "体检".into(),
        ms(day + 1, 9, 5),
        "旧".into(),
        false,
    );
    assert_eq!(
        tomorrow.view_window_at(now, offset).as_deref(),
        Some("once:明天 09:05")
    );

    let later = ReminderEntry::new_once(
        "o3".into(),
        "汇报".into(),
        ms(day + 5, 18, 0),
        "旧".into(),
        true,
    );
    assert_eq!(
        later.view_window_at(now, offset).as_deref(),
        Some("once-done:12-23 18:00")
    );

    let daily = ReminderEntry::new_daily("d1".into(), "晨会".into(), "09:30".into());
    assert_eq!(
        daily.view_window_at(now, offset).as_deref(),
        Some("daily:09:30")
    );

    let interval = ReminderEntry::new_interval(
        "i1".into(),
        "喝水".into(),
        30 * 60_000,
        Some("09:00".into()),
        Some("18:00".into()),
    );
    assert_eq!(
        interval.view_window_at(now, offset).as_deref(),
        Some("09:00-18:00")
    );
}

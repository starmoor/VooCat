//! 命令行子命令解析、选项校验与退出码约定单元测试。
//! 子模块导航：退出码约定 `exit_codes`，静态源码一致性检查 `static_checks`。

use super::*;

mod exit_codes;
mod static_checks;

#[test]
fn values_flags_and_errors() {
    let parse = |args: &[&str]| Opts::parse(args, &["id", "x", "y", "out"], &["headless"]);
    // 负数是值，不是选项。
    let o = parse(&["--x", "-5", "--y", "3"]).unwrap();
    assert_eq!(o.number::<i32>("x").unwrap(), Some(-5));
    assert!(parse(&["--headless"]).unwrap().has("headless"));
    // 带值选项缺值、撞上另一个选项，都报错，不悄悄退回默认值。
    assert!(parse(&["--out"]).is_err());
    assert!(parse(&["--out", "--id"]).is_err());
    assert!(parse(&["--nope"]).is_err());
    assert!(parse(&["extra"]).is_err());
    // 重复给时以第一次为准。
    assert_eq!(
        parse(&["--id", "a", "--id", "b"]).unwrap().get("id"),
        Some("a")
    );
}

#[test]
fn run_options_edges() {
    let parse = |args: &[&str]| Opts::parse(args, RUN_VALUES, RUN_FLAGS).unwrap();
    assert!(run_options(&parse(&["--x", "1"])).is_err());
    assert_eq!(
        run_options(&parse(&["--x", "1", "--y", "2"])).unwrap().pos,
        Some((1, 2))
    );
    assert_eq!(run_options(&parse(&[])).unwrap().pos, None);
    assert!(run_options(&parse(&["--duration", "inf"])).is_err());
    assert_eq!(
        run_options(&parse(&["--duration", "-3"])).unwrap().duration,
        Some(Duration::ZERO)
    );
    for bad in ["nan", "0", "-1", "17", "abc"] {
        assert!(run_options(&parse(&["--scale", bad])).is_err(), "{bad}");
    }
    assert_eq!(
        run_options(&parse(&["--scale", "1.5"])).unwrap().scale,
        Some(1.5)
    );
}

//! `xtask lint` 静态红线校验单元测试：覆盖全部 7 项规则的通过/拦截分支与词法边界。

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;

static SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempRepo(PathBuf);

impl TempRepo {
    fn new(tag: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "voocat-xtask-lint-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let r = Self(dir);
        r.write(
            "crates/whisker-core/Cargo.toml",
            "[package]\nname = \"whisker-core\"\n\n[dependencies]\n# ok\n",
        );
        r.write("crates/xtask/Cargo.toml", "[package]\nname = \"xtask\"\n");
        r.write(
            "crates/voocat/Cargo.toml",
            "[package]\nname = \"voocat\"\n\n[dependencies]\nwhisker-core.workspace = true\n",
        );
        r.write("crates/whisker-core/src/lib.rs", "//! ok。\n");
        r.write(
            "crates/whisker-core/src/geom.rs",
            "//! 几何。\npub fn ok() {}\n",
        );
        r.write(
            "crates/whisker-core/src/event.rs",
            "//! 事件。\nuse crate::behavior::Behavior;\npub struct E(pub Behavior);\n",
        );
        r.write(
            "crates/whisker-core/src/logging.rs",
            "//! 日志。\nuse std::fs;\n",
        );
        r.write(
            "crates/whisker-core/src/paths.rs",
            "//! 路径。\nuse std::fs;\n",
        );
        r.write(
            "crates/whisker-core/src/time.rs",
            "//! 时间。\nuse std::time::Instant;\n",
        );
        r.write(
            "crates/voocat/src/main.rs",
            "//! 入口。\n//! 子模块导航：a `a`、b `b`。\nmod a;\nmod b;\n#[cfg(test)]\nmod t;\n",
        );
        r.write("crates/voocat/src/a.rs", "//! a。\n");
        r.write("crates/voocat/src/b.rs", "//! b。\n");
        r.write("scripts/dev.sh", "#!/bin/sh\n");
        r.write(
            "AGENTS.md",
            "看 `crates/whisker-core/src/geom.rs`、`geom.rs::ok`、`scripts/dev.sh check`、`voocat/src/a.rs`。\n",
        );
        r.write(
            "docs/ROADMAP.md",
            "# 路线\n\n## 状态表\n\n| 轮次 | 目标 | 状态 | 记录 |\n|---|---|---|---|\n| R1 | ok | 完成 | yes |\n| R2 | ok | 进行中 | |\n",
        );
        r
    }

    fn write(&self, rel: &str, content: &str) {
        let p = self.0.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, content).unwrap();
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn clean_fixture_passes_all_checks() {
    let repo = TempRepo::new("clean");
    let problems = check_repo(repo.path());
    assert!(problems.is_empty(), "unexpected: {problems:#?}");
}

#[test]
fn catches_core_and_xtask_deps_and_voocat_tiny_skia() {
    let repo = TempRepo::new("deps");
    repo.write(
        "crates/whisker-core/Cargo.toml",
        "[dependencies]\nserde = \"1\"\n[target.'cfg(unix)'.dependencies.libc]\nversion = \"0.2\"\n",
    );
    repo.write("crates/xtask/Cargo.toml", "[dependencies]\nfoo = \"1\"\n");
    repo.write(
        "crates/voocat/Cargo.toml",
        "[dependencies]\ntiny-skia.workspace = true\n",
    );
    let problems = check_repo(repo.path());
    assert!(problems.iter().any(|p| p.contains("serde")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("libc")), "{problems:?}");
    assert!(
        problems.iter().any(|p| p.contains("xtask/Cargo.toml")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("tiny-skia")),
        "{problems:?}"
    );
}

#[test]
fn catches_core_os_outside_allowlist_and_ignores_cfg_test_and_comments() {
    let repo = TempRepo::new("os");
    repo.write(
        "crates/whisker-core/src/geom.rs",
        "//! 几何。\n// std::fs 注释不算\npub const S: &str = \"std::net::TcpStream\";\n\
         #[cfg(test)]\nmod inline_t {\n    fn x() { let _ = std::fs::read(\"a\"); }\n}\n\
         pub fn bad() { let _ = std::time::Instant::now(); }\n",
    );
    let problems = check_repo(repo.path());
    assert!(
        problems.iter().any(|p| p.contains("std::time")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("Instant::")),
        "{problems:?}"
    );
    assert!(
        !problems.iter().any(|p| p.contains("std::fs")),
        "{problems:?}"
    );
    assert!(
        !problems.iter().any(|p| p.contains("std::net")),
        "{problems:?}"
    );
}

#[test]
fn catches_layering_violations_and_allows_event_behavior_enum() {
    let repo = TempRepo::new("layer");
    repo.write(
        "crates/whisker-core/src/terrain.rs",
        "//! 地形。\nuse crate::{\n    geom::ok,\n    behavior::Behavior,\n};\n",
    );
    repo.write(
        "crates/whisker-core/src/event.rs",
        "//! 事件。\nuse crate::behavior::BehaviorState;\n",
    );
    repo.write(
        "crates/whisker-core/src/behavior.rs",
        "//! 行为。\nuse crate::onboard::OnboardAct;\nuse crate::world::World;\n",
    );
    let problems = check_repo(repo.path());
    assert!(
        problems
            .iter()
            .any(|p| p.contains("terrain.rs") && p.contains("behavior")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("event.rs") && p.contains("BehaviorState")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("behavior.rs") && p.contains("onboard")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("behavior.rs") && p.contains("world")),
        "{problems:?}"
    );
}

#[test]
fn catches_broken_doc_refs_and_skips_code_fences() {
    let repo = TempRepo::new("docs");
    repo.write(
        "AGENTS.md",
        "坏路径 `crates/no/such.rs`、`geom.rs::missing_fn`、`voocat/src/{a,nope}.rs`。\n\
         ```text\n`crates/in/fence.rs`\n```\n",
    );
    let problems = check_repo(repo.path());
    assert!(
        problems.iter().any(|p| p.contains("crates/no/such.rs")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("missing_fn")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("nope.rs")),
        "{problems:?}"
    );
    assert!(
        !problems.iter().any(|p| p.contains("fence.rs")),
        "{problems:?}"
    );
}

#[test]
fn catches_missing_nav_and_omitted_submodule() {
    let repo = TempRepo::new("nav");
    repo.write(
        "crates/voocat/src/main.rs",
        "//! 入口。\n//! 子模块导航：只有 `a`。\nmod a;\nmod b;\n",
    );
    repo.write("crates/voocat/src/sub.rs", "//! 子。\nmod x;\nmod y;\n");
    let problems = check_repo(repo.path());
    assert!(
        problems
            .iter()
            .any(|p| p.contains("main.rs") && p.contains('b')),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("sub.rs") && p.contains("缺少")),
        "{problems:?}"
    );
}

#[test]
fn catches_invalid_roadmap_status_and_rejects_extra_lint_args() {
    let repo = TempRepo::new("roadmap");
    repo.write(
        "docs/ROADMAP.md",
        "## 状态表\n| 轮次 | 目标 | 状态 | 记录 |\n|---|---|---|---|\n| R1 | x | 待定 | |\n",
    );
    let problems = check_repo(repo.path());
    assert!(problems.iter().any(|p| p.contains("待定")), "{problems:?}");
    assert_eq!(run(&["--unknown".to_string()]), 2);
}

//! 测试公用的东西：带进程号与自增序号的临时 mods 目录、往里写 mod 与起宿主的助手、模式匹配的原味对照。

#![cfg(test)]

use std::{cell::Cell, path::PathBuf, rc::Rc};

use serde_json::json;

use crate::{HostFns, ModHost, manifest::Budget, sandbox::Sandbox};

/// 一次测试用的 mods 目录与可拨的时钟。离开作用域时删掉目录。
pub(crate) struct Fixture {
    pub root: PathBuf,
    pub now: Rc<Cell<u64>>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn fixture() -> Fixture {
    // 目录名带进程号与自增序号。只靠时间戳不行：macOS 的 SystemTime 只到微秒，
    // 并行的测试在同一微秒里各建一个目录，名字撞上就互相删。
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "voocat-mod-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    Fixture {
        root,
        now: Rc::new(Cell::new(1_000_000)),
    }
}

impl Fixture {
    /// 写一个 mod。`manifest` 是 `id = ...` 之后的正文。
    pub(crate) fn add(&self, id: &str, manifest: &str, init: &str) -> PathBuf {
        let dir = self.root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}");
        std::fs::write(dir.join("mod.toml"), manifest).unwrap();
        std::fs::write(dir.join("init.lua"), init).unwrap();
        dir
    }

    /// 什么权限都没有的宿主函数：现状是空的，时钟不走。
    pub(crate) fn plain_host_fns() -> Rc<HostFns> {
        Rc::new(HostFns {
            state: Rc::new(|| json!({})),
            now_ms: Rc::new(|| 0),
        })
    }

    /// 按目录里的内容装一遍宿主，断言每个都装上了。
    pub(crate) fn host(&self) -> ModHost {
        let state = Rc::new(|| json!({"presence": "active", "local_time": "13:00"}));
        let now = Rc::clone(&self.now);
        let (host, reports) = ModHost::load(
            &self.root,
            Rc::new(HostFns {
                state,
                now_ms: Rc::new(move || now.get()),
            }),
        );
        for report in &reports {
            assert!(report.ok, "{} 没装上：{}", report.id, report.message);
        }
        host
    }
}

/// 按给定的指令预算与内存上限起一个不装任何 mod 的沙箱，预算已拨满。
pub(crate) fn sandbox(instructions: u64, memory_mb: u64) -> Sandbox {
    let budget = Budget {
        instructions,
        memory_mb,
    };
    let sandbox = Sandbox::new(budget).unwrap();
    sandbox.arm();
    sandbox
}

/// 在沙箱里跑一段代码，交回它的字符串结果；出错时交回错误文本。
pub(crate) fn eval(sandbox: &Sandbox, code: &str) -> String {
    sandbox.arm();
    sandbox
        .lua()
        .load(code)
        .eval::<String>()
        .unwrap_or_else(|e| format!("ERR {e}"))
}

/// 两个 Lua 里都装的助手：把一串返回值压成一行，类型与值都带上。
const SHOW: &str = r##"
function show(...)
    local n = select("#", ...)
    local parts = {}
    for i = 1, n do
        local v = select(i, ...)
        parts[i] = type(v) .. ":" .. tostring(v)
    end
    return n .. "[" .. table.concat(parts, ",") .. "]"
end
"##;

/// 起一个只装了 table 与 string 库的原味 Lua，模式函数还是 C 的那一套，当对照。
pub(crate) fn oracle() -> mlua::Lua {
    let lua = mlua::Lua::new_with(
        mlua::StdLib::TABLE | mlua::StdLib::STRING,
        mlua::LuaOptions::default(),
    )
    .unwrap();
    lua.load(SHOW).exec().unwrap();
    lua
}

/// 给字节串加引号，转成 Lua 的长字符串字面量，测试拼代码用。串里出现的 `]==` 越多，界符里的等号越多。
pub(crate) fn quote(text: &[u8]) -> String {
    let body = String::from_utf8_lossy(text).into_owned();
    let mut equals = String::new();
    loop {
        let close = format!("]{equals}]");
        if !body.contains(&close) {
            return format!("[{equals}[{body}]{equals}]");
        }
        equals.push('=');
    }
}

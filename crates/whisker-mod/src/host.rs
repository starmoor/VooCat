//! 宿主：管 mod 的沙箱与登记结果，把工具调用、钩子、定时器派进去，把意图收出来。
//! 子模块导航：工具/钩子/定时器派发 `dispatch`、装载 `load`、拓扑优先级编排 `order`、声明式台词池 `pools`、只读查询与摘要 `query`。装不上的 mod 只留一条报告，不拦别的 mod，更不拦实例。

use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    rc::Rc,
};

use mlua::Value;
use serde_json::{Value as Json, json};

use crate::{
    api::{AssetReader, HostFns, Registration, Session, install},
    error::ModError,
    intent::Intent,
    manifest::Manifest,
    sandbox::Sandbox,
    tool::NAME_SEPARATOR,
};

/// 连续出错这么多次就把 mod 停到下次重载。偶尔错一次不该让整只 mod 下线，所以平安跑完一次就清零。
const MAX_FAILURES: u32 = 5;
/// 未取走的钩子/定时器错误上限，防调用方长期不调 `take_failures` 时无限增长。
const MAX_UNSAID: usize = 256;

/// 装载结果，进日志与 `voocat mod list`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModReport {
    pub id: String,
    pub ok: bool,
    pub message: String,
}

/// 钩子对一句话的处理结果。`text` 是改写后的话，None 表示维持原话。
#[derive(Debug, Default, PartialEq)]
pub struct SpeechOutcome {
    pub intents: Vec<Intent>,
    pub text: Option<String>,
}

struct Mod {
    manifest: Manifest,
    /// 随程序一起发的那份，不是从盘上装的。
    bundled: bool,
    /// 盘上 mod 的根目录（内置 mod 为 `None`），供安全读取序列帧等只读资产。
    dir: Option<PathBuf>,
    /// 可选声明式序列帧清单 `sprites.toml`。
    sprites: Option<crate::sprites::SpritePackSpec>,
    sandbox: Sandbox,
    session: Rc<RefCell<Session>>,
    registration: Rc<RefCell<Registration>>,
    failures: u32,
    /// 被停用时的原因。
    disabled: Option<String>,
}

pub struct ModHost {
    root: PathBuf,
    host: Rc<HostFns>,
    /// 编进程序的那几份，重载时还要它们。
    bundled: Vec<BundledMod>,
    /// 被记号文件停掉的 id，内置的与盘上的都在内。
    paused: Vec<String>,
    mods: Vec<Mod>,
    /// 多 mod 声明式台词/反馈合并池。
    pools: MergedPools,
    /// 合并池顺序抽样步进计数，确保连续调用即使在同一毫秒内也不会卡住同一种子。
    pool_draw_seq: u64,
    /// 钩子与定时器的回调出过的错，攒着等运行时取走去记日志。工具调用的错直接交给调用方，不进这里。
    unsaid: Vec<ModError>,
}

impl ModHost {
    /// 一个 mod 都没有的空宿主。测试与 headless 用，之后可以 `reload` 换成真的。
    pub fn empty() -> ModHost {
        ModHost {
            root: PathBuf::new(),
            host: Rc::new(HostFns {
                state: Rc::new(|| json!(null)),
                now_ms: Rc::new(|| 0),
            }),
            bundled: Vec::new(),
            paused: Vec::new(),
            mods: Vec::new(),
            pools: MergedPools::new(),
            pool_draw_seq: 0,
            unsaid: Vec::new(),
        }
    }

    /// 按给定种子从合并台词池中确定性抽样一条台词（自动防连续重复）。
    pub fn sample_pooled_speech(&mut self, reason: &str, seed: u64) -> Option<String> {
        self.pools.sample(reason, seed).map(|e| e.text.clone())
    }

    /// 取走钩子与定时器回调出过的错。运行时每进完一次 mod 调一回，取走去记日志，
    /// 不然钩子出错只在宿主里数着，到停用为止作者什么都看不到。
    pub fn take_failures(&mut self) -> Vec<ModError> {
        std::mem::take(&mut self.unsaid)
    }

    fn record_failure(&mut self, error: ModError) {
        if self.unsaid.len() >= MAX_UNSAID {
            self.unsaid.remove(0);
        }
        self.unsaid.push(error);
    }

    /// 在某个 mod 的沙箱里跑一次回调。意图在回调平安跑完后才交出去，中途出错就全丢。
    fn run(
        &mut self,
        index: usize,
        what: &str,
        call: impl FnOnce(&Sandbox) -> mlua::Result<Value>,
    ) -> Result<(Value, Vec<Intent>), ModError> {
        let module = &mut self.mods[index];
        module.sandbox.arm();
        module.session.borrow_mut().intents.clear();
        let called = call(&module.sandbox);
        let value = match called {
            Ok(value) => value,
            Err(e) => {
                module.session.borrow_mut().intents.clear();
                module.failures = module.failures.saturating_add(1);
                let reason = format!(
                    "{what}出错（连续第 {} 次）：{}",
                    module.failures,
                    describe(&e)
                );
                let mut message = reason.clone();
                if out_of_memory(&e)
                    && let Err(collected) = module.sandbox.lua().gc_collect()
                {
                    message.push_str(&format!("；内存不够之后完整回收也失败了：{collected}"));
                }
                if module.failures >= MAX_FAILURES && module.disabled.is_none() {
                    message.push_str(&format!(
                        "；连续出错 {MAX_FAILURES} 次，已停用，`voocat mod reload` 后恢复"
                    ));
                    module.disabled = Some(reason);
                }
                return Err(ModError::runtime(&module.manifest.id, message));
            }
        };
        module.failures = 0;
        let intents = std::mem::take(&mut module.session.borrow_mut().intents);
        Ok((value, intents))
    }
}

/// 这次回调是不是因为内存不够才失败的。错从 Lua 函数里穿过 Rust 这层回来时会被再包一层。
fn out_of_memory(error: &mlua::Error) -> bool {
    match error {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError { cause, .. } => out_of_memory(cause),
        _ => false,
    }
}

/// Lua 的错误转成一行。回调里的错误带栈回溯，压成一行才好进日志。
fn describe(error: &mlua::Error) -> String {
    let text = error.to_string();
    let line: String = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("；");
    line.chars().take(400).collect()
}

mod dispatch;
mod load;
mod order;
mod pools;
mod query;

pub use load::{BundledMod, DISABLED_SUFFIX, MAX_MODS};
pub use order::{OrderCandidate, OrderIssue, OrderPlan, resolve_load_order};
pub use pools::{
    MAX_POOLS_BYTES, MergedPools, ModPools, PoolEntry, PoolLine, PoolMode, ReasonPool,
};

#[cfg(test)]
mod bundled;
#[cfg(test)]
mod cases;
#[cfg(test)]
mod gates;
#[cfg(test)]
mod tools;
#[cfg(test)]
mod v2_cases;

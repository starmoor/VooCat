//! 首次开箱进度持久化以及猫名（`persona.toml`）、大模型配置（`llm.toml`）原子写盘。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::paths::AppDirs;

use super::{Call, Planet, check_base_url, check_key, check_model};

/// 开箱进度持久化（`<数据根>/config/onboard.json`）。
/// 中途退出或被杀后，下次启动从第一个没完成的步骤接着走。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// 已安抚完猫（进入过第三幕）。未完成则下次从包裹重播。
    pub calmed: bool,
    /// 已完成取名（确认或跳过）。
    pub named: bool,
    /// 已完成呼叫喵星（通过、先留着或跳过）。
    pub called: bool,
    /// 整个开箱流程已落户完成。
    pub done: bool,
}

impl Progress {
    pub fn load(dirs: &AppDirs) -> Progress {
        let path = progress_path(dirs);
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Progress>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dirs: &AppDirs) -> io::Result<()> {
        let path = progress_path(dirs);
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::other(format!("序列化开箱进度失败：{e}")))?;
        crate::settings::atomic_write(&path, body.as_bytes())
    }
}

fn progress_path(dirs: &AppDirs) -> std::path::PathBuf {
    dirs.config_dir().join("onboard.json")
}

/// 把名字写进 `<数据根>/config/persona.toml`。文件已经在就只换名字，性格那一栏原样留着。
/// 文件写坏了就重写一份只有名字的。
pub fn save_name(dirs: &AppDirs, name: &str) -> io::Result<()> {
    let path = dirs.config_dir().join("persona.toml");
    let mut table = read_table(&path).unwrap_or_default();
    table.insert("name".into(), toml::Value::String(name.to_string()));
    let text = to_table_text(&table)?;
    crate::settings::atomic_write(&path, text.as_bytes())
}

/// 呼叫喵星通过或「先留着」之后，把填好的内容写进 `<数据根>/config/llm.toml` 并启用。
/// 自己那颗星球缺地址或模型时不写，报错说出来缺的是哪一样。
pub fn save_llm(dirs: &AppDirs, call: &Call) -> io::Result<()> {
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidInput, what.to_string());
    if call.planet == Planet::Custom && call.base_url.trim().is_empty() {
        return Err(invalid("自己那颗星球要填地址"));
    }
    if call.planet == Planet::Custom && call.model.trim().is_empty() {
        return Err(invalid("自己那颗星球要填模型名"));
    }
    let key = check_key(&call.key).map_err(|p| invalid(p.line()))?;
    let mut table = toml::map::Map::new();
    table.insert("enabled".into(), toml::Value::Boolean(true));
    table.insert(
        "provider".into(),
        toml::Value::String(call.planet.as_str().into()),
    );
    table.insert("api_key".into(), toml::Value::String(key));
    if call.planet == Planet::Custom {
        table.insert(
            "base_url".into(),
            toml::Value::String(check_base_url(&call.base_url).map_err(|m| invalid(&m))?),
        );
        table.insert(
            "model".into(),
            toml::Value::String(check_model(&call.model).map_err(|m| invalid(&m))?),
        );
    } else if !call.model.trim().is_empty() {
        table.insert(
            "model".into(),
            toml::Value::String(check_model(&call.model).map_err(|m| invalid(&m))?),
        );
    }
    let text = to_table_text(&table)?;
    crate::settings::atomic_write(&dirs.config_dir().join("llm.toml"), text.as_bytes())
}

/// 读一份 TOML 文件的顶层表。读不出来、或者顶层不是表，都当没有。
fn read_table(path: &Path) -> Option<toml::map::Map<String, toml::Value>> {
    let text = std::fs::read_to_string(path).ok()?;
    match toml::from_str::<toml::Value>(&text).ok()? {
        toml::Value::Table(table) => Some(table),
        _ => None,
    }
}

/// 序列化成一份配置文件。包成顶层的表再交出去。
fn to_table_text(table: &toml::map::Map<String, toml::Value>) -> io::Result<String> {
    toml::to_string(&toml::Value::Table(table.clone()))
        .map_err(|e| io::Error::other(format!("配置序列化失败：{e}")))
}

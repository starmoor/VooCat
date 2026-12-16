//! 首次开箱的纯逻辑：名字校验、暗号校验、进度持久化、呼叫喵星结果归类与配置写盘。
//! 规则与猫说的话见 `docs/ONBOARDING.md` 第三幕与第四幕，错误归类复用 `crate::llm_fail`。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::paths::AppDirs;
use whisker_llm::{Provider, client::LlmError, provider::parse_base_url};
use whisker_render::text::{self, Font};

use crate::llm_fail::CallFailure;

/// 名字最多几个字，与铭牌能刻下的字数一致。
pub const MAX_NAME_CHARS: usize = 8;
/// 暗号最多几个字符。
pub const MAX_KEY_CHARS: usize = 256;

/// 名字哪里不对。每一条对应铭牌上的一个反应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameProblem {
    /// 空的，或者只有空白。
    Empty,
    /// 超过 `MAX_NAME_CHARS` 个字。
    TooLong,
    /// 换行、制表这一类，输入的时候就不该收进来。
    Control(char),
    /// 字体里没有这个字，刻出来是方框。
    Unprintable(char),
}

impl NameProblem {
    /// 猫这时候说的一句话。不说话的交回 None：空名字只是不能确认，控制字符根本没有反应。
    pub fn line(&self) -> Option<&'static str> {
        match self {
            NameProblem::TooLong => Some("铭牌刻不下了"),
            NameProblem::Unprintable(_) => Some("这个字刻不出来"),
            NameProblem::Empty | NameProblem::Control(_) => None,
        }
    }
}

/// 暗号哪里不对。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyProblem {
    Empty,
    TooLong,
    /// 中间夹着空白、换行或别的不可见的字符。
    Malformed,
}

impl KeyProblem {
    /// 猫这时候说的一句话。
    pub fn line(&self) -> &'static str {
        match self {
            KeyProblem::Empty => "暗号呢？",
            KeyProblem::TooLong | KeyProblem::Malformed => "暗号里有怪东西，重新粘一次",
        }
    }
}

/// 组合符号不算一个字：带声调的字母、连起来的 emoji、肤色修饰符都跟着前一个字走。
fn is_combining(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF
    ) || ch == '\u{200D}'
}

/// 不可见的格式控制字符（零宽空格、BOM、方向控制符等），防止绕过非空校验。
fn is_invisible_format(ch: char) -> bool {
    matches!(
        ch as u32,
        0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF
    )
}

/// 检查名字，交回去掉首尾空白后能刻在铭牌上的字。
/// 给了字体就顺带查缺字，铭牌上刻出方框不如不刻。
pub fn check_name(raw: &str, font: Option<&Font>) -> Result<String, NameProblem> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if let Some(ch) = name
        .chars()
        .find(|c| c.is_control() || is_invisible_format(*c))
    {
        return Err(NameProblem::Control(ch));
    }
    if name.chars().filter(|c| !is_combining(*c)).count() > MAX_NAME_CHARS {
        return Err(NameProblem::TooLong);
    }
    if let Some(font) = font
        && let Some(ch) = name
            .chars()
            .find(|c| !c.is_whitespace() && !text::has_glyph(font, *c))
    {
        return Err(NameProblem::Unprintable(ch));
    }
    Ok(name.to_string())
}

/// 检查暗号，交回去掉首尾空白后能用的那一个。只允许 ASCII 可见图形字符，避免全角或不可见字符在请求头里报错。
pub fn check_key(raw: &str) -> Result<String, KeyProblem> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(KeyProblem::Empty);
    }
    if key.chars().count() > MAX_KEY_CHARS {
        return Err(KeyProblem::TooLong);
    }
    if key.chars().any(|c| !c.is_ascii_graphic()) {
        return Err(KeyProblem::Malformed);
    }
    Ok(key.to_string())
}

/// 检查地址，交回规范化之后的。规则与大模型配置读取时的同一条。
pub fn check_base_url(raw: &str) -> Result<String, String> {
    parse_base_url(raw)
}

/// 检查模型名，交回去掉首尾空白后的。
pub fn check_model(raw: &str) -> Result<String, String> {
    let model = raw.trim();
    if model.is_empty() || model.chars().any(char::is_control) {
        return Err("模型名是空的或者带着换行".to_string());
    }
    Ok(model.to_string())
}

/// 选的是哪颗星球。前两颗的地址与模型是现成的，自己那颗要填全。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Planet {
    Glm,
    DeepSeek,
    Custom,
}

impl Planet {
    /// 写进 `llm.toml` 的 `provider`。
    pub fn as_str(self) -> &'static str {
        match self {
            Planet::Glm => "glm",
            Planet::DeepSeek => "deepseek",
            Planet::Custom => "custom",
        }
    }

    pub fn parse(raw: &str) -> Option<Planet> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "glm" | "zhipu" | "bigmodel" => Some(Planet::Glm),
            "deepseek" => Some(Planet::DeepSeek),
            "custom" => Some(Planet::Custom),
            _ => None,
        }
    }
}

/// 一次呼叫喵星填好的内容。
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    pub planet: Planet,
    pub key: String,
    /// 只有 `Planet::Custom` 用得上。
    pub base_url: String,
    /// 预设星球留空时沿用默认模型。
    pub model: String,
}

impl std::fmt::Debug for Call {
    /// 手写 Debug 把 key 打码。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("planet", &self.planet)
            .field("key", &"<隐去>")
            .field(
                "base_url",
                &whisker_llm::redact_url_for_display(&self.base_url),
            )
            .field("model", &self.model)
            .finish()
    }
}

impl Call {
    /// 本地校验并转成可以直接发探活请求的 `Provider`；不合法时返回猫要说的话。
    pub fn to_provider(&self) -> Result<Provider, &'static str> {
        let key = check_key(&self.key).map_err(|p| p.line())?;
        let override_model = (!self.model.trim().is_empty())
            .then(|| check_model(&self.model).map_err(|_| CallFailure::MissingModel.line()))
            .transpose()?;
        match self.planet {
            Planet::Glm => {
                let mut provider = Provider::glm(key);
                if let Some(model) = override_model {
                    provider.model = model;
                }
                Ok(provider)
            }
            Planet::DeepSeek => {
                let mut provider = Provider::deepseek(key);
                if let Some(model) = override_model {
                    provider.model = model;
                }
                Ok(provider)
            }
            Planet::Custom => {
                let base =
                    check_base_url(&self.base_url).map_err(|_| CallFailure::BadUrl.line())?;
                let model = override_model.ok_or_else(|| CallFailure::MissingModel.line())?;
                Ok(Provider {
                    name: "custom".into(),
                    base_url: base,
                    api_key: key,
                    model,
                    extra: serde_json::Map::new(),
                })
            }
        }
    }
}

/// 呼叫喵星探活后的判定结果，与 `docs/ONBOARDING.md` 第四幕结果表逐条对应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallOutcome {
    /// 探活通过：写入并启用配置。
    Passed { line: String },
    /// 402/429 欠费或限流：询问「先留着」，选了才写入并启用。
    AskKeep { line: &'static str },
    /// 其余失败：不写配置，保留表单便于修改重试。
    Failed { line: &'static str },
}

/// 根据探活结果和猫名生成第四幕的猫的反应，复用 `CallFailure` 保证与 R5b 唯一出处。
pub fn evaluate_ping(result: Result<(), &LlmError>, cat_name: &str) -> CallOutcome {
    match result {
        Ok(()) => {
            let name = if cat_name.trim().is_empty() {
                "团子"
            } else {
                cat_name.trim()
            };
            CallOutcome::Passed {
                line: format!("喵星说：欢迎回家，{name}！"),
            }
        }
        Err(err) => {
            let kind = CallFailure::from_error(err);
            let line = kind.line();
            if kind.can_keep_anyway() {
                CallOutcome::AskKeep { line }
            } else {
                CallOutcome::Failed { line }
            }
        }
    }
}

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

#[cfg(test)]
mod tests;

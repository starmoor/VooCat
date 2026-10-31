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
        match self.planet {
            Planet::Glm => Ok(Provider::glm(key)),
            Planet::DeepSeek => Ok(Provider::deepseek(key)),
            Planet::Custom => {
                let base =
                    check_base_url(&self.base_url).map_err(|_| CallFailure::BadUrl.line())?;
                let model =
                    check_model(&self.model).map_err(|_| CallFailure::MissingModel.line())?;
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
mod tests {
    use super::*;

    fn scratch(tag: &str) -> AppDirs {
        let dir = std::env::temp_dir().join(format!("voocat-onboard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        AppDirs { home: dir }
    }

    fn system_font() -> Option<Font> {
        Font::load_system().ok()
    }

    #[test]
    fn a_name_is_trimmed_and_counted_by_visible_characters() {
        assert_eq!(check_name("  团子 \n", None).unwrap(), "团子");
        assert_eq!(
            check_name(&"字".repeat(MAX_NAME_CHARS), None)
                .unwrap()
                .len(),
            24
        );
        assert_eq!(
            check_name(&"字".repeat(MAX_NAME_CHARS + 1), None),
            Err(NameProblem::TooLong)
        );
        assert_eq!(
            check_name(&"e\u{301}".repeat(MAX_NAME_CHARS), None)
                .unwrap()
                .chars()
                .count(),
            16
        );
        assert_eq!(
            check_name(&"e\u{301}".repeat(MAX_NAME_CHARS + 1), None),
            Err(NameProblem::TooLong)
        );
    }

    #[test]
    fn blank_and_control_characters_are_not_names() {
        assert_eq!(check_name("", None), Err(NameProblem::Empty));
        assert_eq!(check_name("  \t ", None), Err(NameProblem::Empty));
        assert_eq!(check_name("团\n子", None), Err(NameProblem::Control('\n')));
        assert_eq!(NameProblem::Empty.line(), None);
        assert_eq!(NameProblem::Control('\n').line(), None);
        assert_eq!(NameProblem::TooLong.line(), Some("铭牌刻不下了"));
    }

    #[test]
    fn characters_the_font_cannot_draw_are_refused() {
        let Some(font) = system_font() else {
            return;
        };
        assert_eq!(check_name("团子", Some(&font)).unwrap(), "团子");
        assert_eq!(check_name("Xu Mao", Some(&font)).unwrap(), "Xu Mao");
        assert_eq!(
            check_name("🐱", Some(&font)),
            Err(NameProblem::Unprintable('🐱'))
        );
        assert_eq!(
            NameProblem::Unprintable('🐱').line(),
            Some("这个字刻不出来")
        );
        assert_eq!(check_name("🐱", None).unwrap(), "🐱");
    }

    #[test]
    fn a_key_is_trimmed_and_must_not_hide_whitespace_inside() {
        assert_eq!(check_key("  sk-abc\n").unwrap(), "sk-abc");
        assert_eq!(check_key("   "), Err(KeyProblem::Empty));
        assert_eq!(check_key("sk-abc def"), Err(KeyProblem::Malformed));
        assert_eq!(check_key("sk-abc\ndef"), Err(KeyProblem::Malformed));
        assert_eq!(check_key("sk-abc\u{7F}"), Err(KeyProblem::Malformed));
        assert_eq!(
            check_key(&"k".repeat(MAX_KEY_CHARS)).unwrap().len(),
            MAX_KEY_CHARS
        );
        assert_eq!(
            check_key(&"k".repeat(MAX_KEY_CHARS + 1)),
            Err(KeyProblem::TooLong)
        );
        assert_eq!(KeyProblem::Empty.line(), "暗号呢？");
        assert_eq!(KeyProblem::Malformed.line(), "暗号里有怪东西，重新粘一次");
    }

    #[test]
    fn call_validation_and_ping_outcomes_match_spec() {
        let empty = Call {
            planet: Planet::Glm,
            key: " ".into(),
            base_url: String::new(),
            model: String::new(),
        };
        assert_eq!(empty.to_provider().unwrap_err(), "暗号呢？");

        let bad_url = Call {
            planet: Planet::Custom,
            key: "sk-1".into(),
            base_url: "example.com".into(),
            model: "m".into(),
        };
        assert_eq!(bad_url.to_provider().unwrap_err(), "这个地址飞不到喵星");

        let no_model = Call {
            planet: Planet::Custom,
            key: "sk-1".into(),
            base_url: "http://127.0.0.1:8000/v1".into(),
            model: "  ".into(),
        };
        assert_eq!(
            no_model.to_provider().unwrap_err(),
            "喵星有很多个，要说找哪一个"
        );

        assert_eq!(
            evaluate_ping(Ok(()), "小橘"),
            CallOutcome::Passed {
                line: "喵星说：欢迎回家，小橘！".into()
            }
        );
        assert_eq!(
            evaluate_ping(Err(&LlmError::Status(429, String::new())), "小橘"),
            CallOutcome::AskKeep {
                line: "喵星电话卡欠费了"
            }
        );
        assert_eq!(
            evaluate_ping(Err(&LlmError::Status(401, String::new())), "小橘"),
            CallOutcome::Failed {
                line: "喵星不认这个暗号，key 再看看"
            }
        );
        assert_eq!(
            evaluate_ping(Err(&LlmError::Transport("timeout".into())), "小橘"),
            CallOutcome::Failed {
                line: "呼叫发不出去，看看网络和地址"
            }
        );
        assert_eq!(
            evaluate_ping(Err(&LlmError::Stream("empty".into())), "小橘"),
            CallOutcome::Failed {
                line: "接通了但对面不说话，模型名再看看"
            }
        );
    }

    #[derive(serde::Deserialize, Default)]
    #[serde(default, deny_unknown_fields)]
    struct PersonaFile {
        name: Option<String>,
        traits: Option<String>,
    }

    fn read_persona(dirs: &AppDirs) -> PersonaFile {
        let text = std::fs::read_to_string(dirs.config_dir().join("persona.toml")).unwrap();
        toml::from_str(&text).expect("写出来的人设文件要能读回去")
    }

    #[test]
    fn saving_a_name_and_llm_and_progress_round_trip() {
        let dirs = scratch("roundtrip");
        save_name(&dirs, "咪咪").unwrap();
        assert_eq!(read_persona(&dirs).name.as_deref(), Some("咪咪"));

        let call = Call {
            planet: Planet::Custom,
            key: "sk-test".into(),
            base_url: "http://127.0.0.1:8000/v1/".into(),
            model: "local-model".into(),
        };
        save_llm(&dirs, &call).unwrap();
        let loaded = crate::llm_config::load(&dirs).unwrap().expect("应当启用");
        assert_eq!(loaded.provider.name, "custom");
        assert_eq!(loaded.provider.base_url, "http://127.0.0.1:8000/v1");
        assert_eq!(loaded.provider.model, "local-model");
        assert_eq!(loaded.provider.api_key, "sk-test");

        let p = Progress {
            calmed: true,
            named: true,
            called: false,
            done: false,
        };
        p.save(&dirs).unwrap();
        assert_eq!(Progress::load(&dirs), p);
        let _ = std::fs::remove_dir_all(&dirs.home);
    }
}

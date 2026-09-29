//! 配色包：把 mod 用 `voocat.look` 交来的一张表合进猫的配色。
//! 只认八个颜色名与 `#RRGGBB`，别的都报错并指出是哪一项，作者照着改就行。

use serde_json::Value;
use tiny_skia::Color;

use crate::cat::Look;

/// 配色包能改的颜色，与 `Look` 的字段一一对应，顺序也一致。
pub const COLOR_KEYS: [&str; 8] = [
    "fur", "stripe", "far", "cream", "outline", "pink", "eye", "blush",
];

impl Look {
    /// 按 `overrides` 改配色，没写的颜色保持原样。`overrides` 是 mod 交来的那张表。
    /// 出现不认识的名字、或者值不是颜色，都报错。
    pub fn with_overrides(&self, overrides: &Value) -> Result<Look, String> {
        let Some(map) = overrides.as_object() else {
            return Err("voocat.look 要给一张表，形如 { fur = \"#808080\" }".into());
        };
        if map.is_empty() {
            return Err(format!(
                "voocat.look 至少给一个颜色，可改的有：{}",
                COLOR_KEYS.join("、")
            ));
        }
        let mut look = *self;
        for (key, value) in map {
            let color = parse_hex(value)?;
            match key.as_str() {
                "fur" => look.fur = color,
                "stripe" => look.stripe = color,
                "far" => look.far = color,
                "cream" => look.cream = color,
                "outline" => look.outline = color,
                "pink" => look.pink = color,
                "eye" => look.eye = color,
                "blush" => look.blush = color,
                other => {
                    return Err(format!(
                        "voocat.look 不认识 {other:?}，可改的颜色有：{}",
                        COLOR_KEYS.join("、")
                    ));
                }
            }
        }
        Ok(look)
    }

    /// 配色表里的每一项，按 `COLOR_KEYS` 的顺序。`voocat status` 与测试用。
    pub fn colors(&self) -> [(&'static str, Color); 8] {
        [
            ("fur", self.fur),
            ("stripe", self.stripe),
            ("far", self.far),
            ("cream", self.cream),
            ("outline", self.outline),
            ("pink", self.pink),
            ("eye", self.eye),
            ("blush", self.blush),
        ]
    }
}

/// `#RRGGBB` 或三位的简写 `#RGB`，不分大小写。别的一律不认：颜色名、带透明度的、CSS 的 `rgb()`，
/// 认起来没个头，也容易各家工具画得不一样。
fn parse_hex(value: &Value) -> Result<Color, String> {
    let Some(text) = value.as_str() else {
        return Err(format!(
            "voocat.look 的颜色要写成 \"#RRGGBB\" 这样的字符串，现在给的是 {value}"
        ));
    };
    let digits = text
        .strip_prefix('#')
        .ok_or_else(|| format!("voocat.look 的颜色要以 # 开头：{text:?}"))?;
    let expand = |pair: &str| {
        u8::from_str_radix(pair, 16)
            .map_err(|_| format!("voocat.look 的颜色里有不认识的字符：{text:?}"))
    };
    let (r, g, b) = match digits.len() {
        6 => (
            expand(&digits[0..2])?,
            expand(&digits[2..4])?,
            expand(&digits[4..6])?,
        ),
        3 => {
            let doubled = |at: usize| {
                let digit = digits.as_bytes()[at];
                expand(std::str::from_utf8(&[digit, digit]).unwrap_or(""))
            };
            (doubled(0)?, doubled(1)?, doubled(2)?)
        }
        _ => {
            return Err(format!(
                "voocat.look 的颜色要像 \"#RRGGBB\" 或 \"#RGB\"，现在是 {text:?}"
            ));
        }
    };
    Ok(Color::from_rgba8(r, g, b, 255))
}

#[cfg(test)]
mod cases {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_color_can_be_overridden_and_the_rest_stay() {
        let base = Look::orange();
        let grey = base
            .with_overrides(&json!({"fur": "#808080", "eye": "#202020"}))
            .unwrap();
        assert_eq!(grey.fur, Color::from_rgba8(0x80, 0x80, 0x80, 255));
        assert_eq!(grey.eye, Color::from_rgba8(0x20, 0x20, 0x20, 255));
        assert_eq!(grey.stripe, base.stripe);
        assert_eq!(grey.blush, base.blush);
        // 全部八个都能改，键表与字段对得上。
        let all: serde_json::Map<String, Value> = COLOR_KEYS
            .iter()
            .enumerate()
            .map(|(index, key)| (key.to_string(), json!(format!("#{:06x}", index * 0x111111))))
            .collect();
        let changed = base.with_overrides(&Value::Object(all)).unwrap();
        for (index, (_, color)) in changed.colors().iter().enumerate() {
            let want = index as u32 * 0x111111;
            assert_eq!(
                *color,
                Color::from_rgba8((want >> 16) as u8, (want >> 8) as u8, want as u8, 255),
                "{index}"
            );
        }
        assert_ne!(changed.fur, base.fur);
    }

    #[test]
    fn shorthand_and_case_are_accepted() {
        let base = Look::orange();
        let look = base.with_overrides(&json!({"fur": "#AbC"})).unwrap();
        assert_eq!(look.fur, Color::from_rgba8(0xAA, 0xBB, 0xCC, 255));
    }

    #[test]
    fn mistakes_name_the_offending_item() {
        let base = Look::orange();
        let error = base
            .with_overrides(&json!({"tail": "#000000"}))
            .unwrap_err();
        assert!(
            error.contains("\"tail\"") && error.contains("fur"),
            "{error}"
        );
        for (value, needle) in [
            (json!("808080"), "# 开头"),
            (json!("#8080"), "RRGGBB"),
            (json!("#8080G0"), "不认识的字符"),
            (json!("#80808080"), "RRGGBB"),
            (json!(0x808080), "字符串"),
            (json!(null), "字符串"),
            (json!(["#808080"]), "字符串"),
        ] {
            let error = base.with_overrides(&json!({"fur": value})).unwrap_err();
            assert!(error.contains(needle), "{value}: {error}");
        }
        assert!(
            base.with_overrides(&json!({}))
                .unwrap_err()
                .contains("至少")
        );
        assert!(
            base.with_overrides(&json!("#808080"))
                .unwrap_err()
                .contains("一张表")
        );
        assert!(
            base.with_overrides(&json!(["fur"]))
                .unwrap_err()
                .contains("一张表")
        );
    }

    #[test]
    fn a_recolored_cat_still_renders() {
        let base = Look::orange();
        let shadow = base
            .with_overrides(&json!({
                "fur": "#5b5f7a", "stripe": "#474a63", "far": "#50536d", "cream": "#c9cbdb",
                "outline": "#1e2030", "pink": "#c98a9a", "eye": "#f4d35e", "blush": "#a9738a"
            }))
            .unwrap();
        let frame = crate::cat::render(&whisker_core::pose::Pose::default(), &shadow, 1.0)
            .expect("换了配色也要画得出来");
        assert!(frame.is_opaque_at(80, 110));
        assert_eq!(
            (frame.width, frame.height),
            (crate::cat::CANVAS, crate::cat::CANVAS)
        );
    }
}

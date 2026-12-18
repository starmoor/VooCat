//! 配色包：把 mod 用 `voocat.look` 交来的一张表合进猫的配色。
//! 只认八个颜色名与 `#RRGGBB`、`#RGB` 两种写法，别的都报错并指出是哪一项，作者照着改就行。
//! 品种专属手绘毛色预设表见子模块 `look/breeds.rs`。

use serde_json::Value;
use tiny_skia::Color;

use crate::cat::Look;

mod breeds;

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
            // 先认键再看值：键写错的时候，作者要听到的是这个名字不认识，不是它的值不像颜色。
            let slot = match key.as_str() {
                "fur" => &mut look.fur,
                "stripe" => &mut look.stripe,
                "far" => &mut look.far,
                "cream" => &mut look.cream,
                "outline" => &mut look.outline,
                "pink" => &mut look.pink,
                "eye" => &mut look.eye,
                "blush" => &mut look.blush,
                other => {
                    return Err(format!(
                        "voocat.look 不认识 {other:?}，可改的颜色有：{}",
                        COLOR_KEYS.join("、")
                    ));
                }
            };
            *slot = parse_hex(key, value)?;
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
/// 报错里带上键名：八个颜色里错的是哪一个，作者不用挨个对。
fn parse_hex(key: &str, value: &Value) -> Result<Color, String> {
    let Some(text) = value.as_str() else {
        return Err(format!(
            "voocat.look 的 {key} 要写成 \"#RRGGBB\" 这样的字符串，现在给的是 {value}"
        ));
    };
    let wrong = |what: &str| format!("voocat.look 的 {key} {what}，现在是 {text:?}");
    let Some(digits) = text.strip_prefix('#') else {
        return Err(wrong("要以 # 开头"));
    };
    // 十六进制全是 ASCII。`#橙橙` 也是六个字节，按字节位置切成三段会切在字中间，所以先看这一条。
    if !digits.is_ascii() {
        return Err(wrong("要像 \"#RRGGBB\" 或 \"#RGB\""));
    }
    // 一位一位地认，不走 from_str_radix：它认正负号，`#+f0f0f` 也会被当成颜色。
    let digit = |at: usize| -> Result<u8, String> {
        let byte = digits.as_bytes()[at];
        if !byte.is_ascii_hexdigit() {
            return Err(wrong("里有不认识的字符，只能用 0-9、a-f"));
        }
        Ok(match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => byte - b'A' + 10,
        })
    };
    let (r, g, b) = match digits.len() {
        6 => (
            digit(0)? * 16 + digit(1)?,
            digit(2)? * 16 + digit(3)?,
            digit(4)? * 16 + digit(5)?,
        ),
        3 => (digit(0)? * 17, digit(1)? * 17, digit(2)? * 17),
        _ => return Err(wrong("要像 \"#RRGGBB\" 或 \"#RGB\"")),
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
    fn colors_with_other_scripts_in_them_are_errors_not_crashes() {
        let base = Look::orange();
        // 也是六个字节，只是里面是汉字：按字节位置切成三段会切在字中间。
        for value in [
            json!("#橙橙"),
            json!("#aé123"),
            json!("#é1234"),
            json!("#abé12"),
        ] {
            let error = base.with_overrides(&json!({"fur": value})).unwrap_err();
            assert!(
                error.contains("fur") && error.contains("RRGGBB"),
                "{value}: {error}"
            );
        }
        for value in [json!("#橙"), json!("#橙红"), json!("#aé")] {
            let error = base.with_overrides(&json!({"eye": value})).unwrap_err();
            assert!(
                error.contains("eye") && error.contains("RRGGBB"),
                "{value}: {error}"
            );
        }
        // 十六进制里没有正负号，`#+f0f0f` 不是颜色。
        let error = base.with_overrides(&json!({"fur": "#+f0f0f"})).unwrap_err();
        assert!(
            error.contains("fur") && error.contains("不认识的字符"),
            "{error}"
        );
        assert_eq!(
            base.with_overrides(&json!({"fur": "#0f0f0f"})).unwrap().fur,
            Color::from_rgba8(0x0f, 0x0f, 0x0f, 255)
        );
    }

    #[test]
    fn a_bad_value_names_its_own_key_and_nothing_else() {
        let base = Look::orange();
        let error = base
            .with_overrides(&json!({"fur": "808080", "eye": "#ff0000"}))
            .unwrap_err();
        assert!(error.contains("fur") && !error.contains("eye"), "{error}");
        let error = base
            .with_overrides(&json!({"fur": "#808080", "blush": "#ff0000", "tail": 7}))
            .unwrap_err();
        assert!(error.contains("tail"), "{error}");
        // 键写错时先说键，不去挑它的值。
        let error = base
            .with_overrides(&json!({"body": "不是颜色"}))
            .unwrap_err();
        assert!(
            error.contains("body") && error.contains("可改的颜色") && !error.contains("不是颜色"),
            "{error}"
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
        // 腮红配色改写必须真正反映到渲染像素上。
        let blush_pose = whisker_core::pose::Pose {
            blush: 1.0,
            ..Default::default()
        };
        let green = base.with_overrides(&json!({"blush": "#00ff00"})).unwrap();
        let blue = base.with_overrides(&json!({"blush": "#0000ff"})).unwrap();
        assert_ne!(
            crate::cat::render(&blush_pose, &green, 1.0).unwrap().rgba,
            crate::cat::render(&blush_pose, &blue, 1.0).unwrap().rgba,
        );
    }
}

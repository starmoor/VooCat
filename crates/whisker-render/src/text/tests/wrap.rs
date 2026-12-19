//! 文本折行逻辑的单元测试：以假字宽验证中英文断行、标点避头与显式换行。

use super::*;

/// 测试环境不一定有中文字体，排版逻辑用假字宽验证。
fn fake_layout(text: &str, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        wrap_paragraph(
            paragraph,
            max_width,
            |c| if c == ' ' { 3.0 } else { 10.0 },
            &mut lines,
        );
    }
    lines
}

#[test]
fn cjk_breaks_anywhere_except_before_punctuation() {
    assert_eq!(
        fake_layout("今天天气不错我们去公园吧", 60.0),
        vec!["今天天气不错", "我们去公园吧"]
    );
    // 句号不能打头，所以“吧”被一起带到下一行。
    assert_eq!(
        fake_layout("今天天气不错我们去公园吧。", 60.0),
        vec!["今天天气不错", "我们去公园", "吧。"]
    );
}

#[test]
fn latin_breaks_at_spaces() {
    assert_eq!(
        fake_layout("hello world foo", 95.0),
        vec!["hello", "world foo"]
    );
    // 放不下一个词时才硬切。
    assert_eq!(fake_layout("hello world", 50.0), vec!["hello", "world"]);
    // 没有空格的长词硬切。
    assert_eq!(
        fake_layout("abcdefghij", 30.0),
        vec!["abc", "def", "ghi", "j"]
    );
    // 连着几个空格时断在最后一个后面，行尾一个都不留。
    assert_eq!(fake_layout("ab   cd", 20.0), vec!["ab", "cd"]);
}

#[test]
fn explicit_newlines_and_empty() {
    assert_eq!(fake_layout("a\n\nb", 100.0), vec!["a", "", "b"]);
    // 只有空格的段落与空段落一样算空行；`\r\n` 不留痕。
    assert_eq!(fake_layout("a\n   \nb", 100.0), vec!["a", "", "b"]);
    assert_eq!(fake_layout("a\r\nb", 100.0), vec!["a", "b"]);
}

//! 脑子台词清洗、引号边界处理与聊天历史长度上限单元测试。

use super::super::*;

#[test]
fn speech_is_one_clean_line() {
    assert_eq!(clean_speech("  “主人回来啦！” \n"), "主人回来啦！");
    assert_eq!(clean_speech("「先去\n喝口水」\t  喵"), "「先去 喝口水」 喵");
    assert_eq!(clean_speech(" \"quoted\" "), "quoted");
    assert_eq!(clean_speech("『喵』"), "喵");
    assert_eq!(clean_speech("\n  \n"), "");
    // 句中的引号是语气，只有成对包住整句的才去掉。
    assert_eq!(clean_speech("他说“好”"), "他说“好”");
    assert_eq!(clean_speech("“好"), "“好");
    // 控制字符去掉，换行并成空格。先断词再去控制字符，两头的字不会粘在一起。
    assert_eq!(clean_speech("起来\r\n走\u{1b}[31m走"), "起来 走[31m走");
    assert_eq!(clean_speech("\u{0}\u{7f}"), "");
}

#[test]
fn history_is_capped_in_length_as_well_as_count() {
    use crate::runtime::MAX_CHAT_CHARS;
    let mut brain = Brain::fake(Memory::default(), |_| unreachable!());
    // 模型回了一篇长的：气泡里只放得下几十个字，历史里也不能整段带着走。
    let long = "喵".repeat(MAX_CHAT_CHARS * 20 + 7);
    brain.remember_turn(long.clone(), long.clone());
    let history = brain.history();
    assert_eq!(history.len(), 2);
    for message in history {
        assert_eq!(message.content.chars().count(), MAX_CHAT_CHARS);
    }
    // 短的原样保留，多的字节数都不多。
    brain.remember_turn("在吗".into(), "在".into());
    assert_eq!(brain.history()[2].content, "在吗");
    assert_eq!(brain.history()[3].content, "在");
}

#[test]
fn speech_that_is_all_quotes_terminates_on_char_boundaries() {
    // 直引号两头一样，整篇都是它也一层层剥到空；奇数个剩一个，单个字不动。
    assert_eq!(clean_speech(&"\"".repeat(10_000)), "");
    assert_eq!(clean_speech(&"\"".repeat(7)), "\"");
    assert_eq!(clean_speech("「"), "「");
    assert_eq!(clean_speech("「」"), "");
    // 开引号连着开引号、闭引号连着闭引号，才是层层包着的，几层一起剥。
    assert_eq!(
        clean_speech(&format!("{}{}", "“".repeat(3_000), "”".repeat(3_000))),
        ""
    );
    assert_eq!(clean_speech("「『喵』」"), "喵");
    // 一开一闭交替排开的只剥最外层，剩下的是反向的，不算成对。朝同一个方向的也不算。
    assert_eq!(clean_speech(&"“”".repeat(3)), "”“”“");
    assert_eq!(clean_speech(&"“".repeat(9999)), "“".repeat(9999));
    assert_eq!(clean_speech("”好“"), "”好“");
    // 引号里夹着空白也算包着整句。
    assert_eq!(clean_speech("“ \n ”"), "");
}

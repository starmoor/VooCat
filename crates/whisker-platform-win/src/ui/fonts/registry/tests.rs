//! 字体注册表匹配打分、扩展名过滤与新增字面择优单元测试。

use super::*;

#[test]
fn score_prefers_requested_weight_and_matches_ttc_compound() {
    let regular =
        score_font_name_for_weight("noto sans sc", "Noto Sans SC Regular (TrueType)", 400).unwrap();
    let bold_for_reg =
        score_font_name_for_weight("noto sans sc", "Noto Sans SC Bold (TrueType)", 400).unwrap();
    let bold_for_bold =
        score_font_name_for_weight("noto sans sc", "Noto Sans SC Bold (TrueType)", 700).unwrap();
    let reg_for_bold =
        score_font_name_for_weight("noto sans sc", "Noto Sans SC Regular (TrueType)", 700).unwrap();
    assert!(regular.0 > bold_for_reg.0 && regular.1);
    assert!(bold_for_bold.0 > reg_for_bold.0 && bold_for_bold.1 && !reg_for_bold.1);

    let msyh_light = score_font_name_for_weight(
        "microsoft yahei ui",
        "Microsoft YaHei Light & Microsoft YaHei UI Light (TrueType)",
        300,
    )
    .unwrap();
    let msyh_bold = score_font_name_for_weight(
        "microsoft yahei ui",
        "Microsoft YaHei Bold & Microsoft YaHei UI Bold (TrueType)",
        700,
    )
    .unwrap();
    assert_eq!(msyh_light, (100, true));
    assert_eq!(msyh_bold, (100, true));

    let deng_bold =
        score_font_name_for_weight("dengxian", "DengXian Bold (TrueType)", 700).unwrap();
    assert_eq!(deng_bold, (100, true));

    assert!(
        score_font_name_for_weight("noto sans sc", "Noto Sans SCExtra (TrueType)", 400).is_none()
    );
}

#[test]
fn supported_ext_filters_non_fonts() {
    assert!(is_supported_font_ext(Path::new("MiSans.TTF")));
    assert!(is_supported_font_ext(Path::new("NotoSansCJK.ttc")));
    assert!(is_supported_font_ext(Path::new("IBMPlex.otf")));
    assert!(!is_supported_font_ext(Path::new("readme.txt")));
}

#[test]
fn pick_newly_registered_face_prefers_sc_over_tc_and_dot_names() {
    let mut before = std::collections::HashMap::new();
    before.insert("microsoft yahei ui".into(), "Microsoft YaHei UI".into());
    let mut after = before.clone();
    after.insert(".sf ns".into(), ".SF NS".into());
    after.insert("苹方-繁".into(), "苹方-繁".into());
    after.insert("苹方-简".into(), "苹方-简".into());
    assert_eq!(
        pick_newly_registered_face(&before, &after).as_deref(),
        Some("苹方-简")
    );
}

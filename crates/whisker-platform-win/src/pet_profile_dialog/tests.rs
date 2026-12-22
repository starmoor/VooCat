//! 「我的猫咪」档案弹窗保存补丁校验的单元测试。

use super::*;
use whisker_core::stats::Breed;

#[test]
fn validates_profile_patch_for_save() {
    let patch = validate_profile_patch(
        "  小橘  ",
        5,
        "18",
        "70",
        "20",
        "85",
        vec!["喜欢晒太阳".into()],
        vec!["旧习惯".into()],
    )
    .expect("有效输入应通过校验");
    assert_eq!(patch.name, "小橘");
    assert_eq!(patch.breed, Breed::Ragdoll);
    assert_eq!(patch.age_months, 18.0);
    assert_eq!(patch.personality_clinginess, 70);
    assert_eq!(patch.personality_tsundere, 20);
    assert_eq!(patch.personality_chattiness, 85);
    assert_eq!(patch.add_memories, vec!["喜欢晒太阳"]);
    assert_eq!(patch.remove_memories, vec!["旧习惯"]);

    assert!(validate_profile_patch("   ", 0, "12", "50", "30", "50", vec![], vec![]).is_err());
    assert!(validate_profile_patch("小橘", 0, "0", "50", "30", "50", vec![], vec![]).is_err());
    assert!(validate_profile_patch("小橘", 0, "abc", "50", "30", "50", vec![], vec![]).is_err());
    assert!(validate_profile_patch("小橘", 0, "12", "101", "30", "50", vec![], vec![]).is_err());
    assert!(validate_profile_patch("小橘", 0, "12", "50", "abc", "50", vec![], vec![]).is_err());
}

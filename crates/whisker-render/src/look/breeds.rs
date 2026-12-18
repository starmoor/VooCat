//! 按 `Breed` 品种提供专属手绘毛色预设与花纹模式表。

use whisker_core::stats::Breed;

use crate::cat::{CoatPattern, Look, rgb};

impl Look {
    /// 按 `Breed` 品种返回专属手绘毛色预设与花纹模式（`OrangeTabby` 与 `Look::orange()` 严格一致）。
    pub fn from_breed(breed: Breed) -> Look {
        match breed {
            Breed::OrangeTabby => Self::orange(),
            Breed::CowCat => Look {
                fur: rgb(0xF7_F5_F0),
                stripe: rgb(0x2E_30_38),
                far: rgb(0xE0_E2_E8),
                cream: rgb(0xFF_FD_FA),
                outline: rgb(0x22_24_2C),
                pink: rgb(0xF3_A8_AF),
                eye: rgb(0xB2_C4_3E),
                blush: rgb(0xF6_AE_AA),
                pattern: CoatPattern::Bicolor,
                patch: rgb(0x2E_30_38),
            },
            Breed::Calico => Look {
                fur: rgb(0xFA_F4_EC),
                stripe: rgb(0xEC_94_44),
                far: rgb(0xE6_DC_D0),
                cream: rgb(0xFF_FA_F2),
                outline: rgb(0x3C_2B_24),
                pink: rgb(0xF5_A4_A0),
                eye: rgb(0xC2_A0_3C),
                blush: rgb(0xF6_A4_9E),
                pattern: CoatPattern::Calico,
                patch: rgb(0x36_32_34),
            },
            Breed::DragonLi => Look {
                fur: rgb(0xA4_94_7E),
                stripe: rgb(0x4E_42_36),
                far: rgb(0x88_7A_66),
                cream: rgb(0xF0_E6_D6),
                outline: rgb(0x2E_26_20),
                pink: rgb(0xDF_9A_96),
                eye: rgb(0x6D_A8_58),
                blush: rgb(0xE9_9E_96),
                pattern: CoatPattern::Tabby,
                patch: rgb(0x4E_42_36),
            },
            Breed::BritishShorthair => Look {
                fur: rgb(0x8E_9B_AC),
                stripe: rgb(0x72_80_92),
                far: rgb(0x7A_87_98),
                cream: rgb(0xD2_DA_E4),
                outline: rgb(0x32_39_47),
                pink: rgb(0xD8_9F_A8),
                eye: rgb(0xDE_8C_2E),
                blush: rgb(0xE2_A4_AE),
                pattern: CoatPattern::Solid,
                patch: rgb(0x72_80_92),
            },
            Breed::Ragdoll => Look {
                fur: rgb(0xF6_EF_E6),
                stripe: rgb(0x8E_75_65),
                far: rgb(0xE2_D5_C6),
                cream: rgb(0xFF_FB_F6),
                outline: rgb(0x4A_38_2E),
                pink: rgb(0xF2_B0_B2),
                eye: rgb(0x68_A8_EA),
                blush: rgb(0xF4_B2_B8),
                pattern: CoatPattern::Colorpoint,
                patch: rgb(0x8E_75_65),
            },
            Breed::Siamese => Look {
                fur: rgb(0xEF_E2_CE),
                stripe: rgb(0x5C_45_38),
                far: rgb(0xDC_C8_AE),
                cream: rgb(0xF9_F1_E4),
                outline: rgb(0x32_24_1D),
                pink: rgb(0xD6_9A_94),
                eye: rgb(0x58_9E_E8),
                blush: rgb(0xE6_A2_9B),
                pattern: CoatPattern::Siamese,
                patch: rgb(0x5C_45_38),
            },
            Breed::AmericanShorthair => Look {
                fur: rgb(0xC8_CD_D4),
                stripe: rgb(0x525964),
                far: rgb(0xB0_B7_C0),
                cream: rgb(0xF0_F3_F6),
                outline: rgb(0x2E_33_3C),
                pink: rgb(0xEE_A2_A8),
                eye: rgb(0x8A_B4_56),
                blush: rgb(0xF2_A8_AE),
                pattern: CoatPattern::ClassicTabby,
                patch: rgb(0x525964),
            },
        }
    }
}

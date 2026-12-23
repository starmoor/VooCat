//! 多槽位位掩码配饰数据模型（ID-90）：支持跨部位混搭、多槽位占件互斥与软遮挡默认项圈。

/// 身体配饰槽位位掩码（单个配饰可占据一个或多个槽位，如头顶+耳侧连体兜帽）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccessorySlot(u8);

impl AccessorySlot {
    /// 不占任何槽位（用于 `AccessoryKind::None`）。
    pub const NONE: Self = Self(0);
    /// 头顶（草帽、头饰等）。
    pub const HEAD_TOP: Self = Self(1 << 0);
    /// 耳侧（发夹、耳饰等）。
    pub const EAR_SIDE: Self = Self(1 << 1);
    /// 面部（圆框眼镜、墨镜等）。
    pub const FACE: Self = Self(1 << 2);
    /// 颈部（领结、围巾等）。
    pub const NECK: Self = Self(1 << 3);
    /// 背部（预留：小披风、小背包等）。
    pub const BACK: Self = Self(1 << 4);

    /// 返回底层槽位位掩码。
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// 合并两个槽位掩码（用于多槽位占件）。
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// 判断两个槽位掩码是否存在重叠。
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// 是否未占用任何槽位。
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// 猫猫可佩戴的程序化小配饰 / 季节头饰类型（默认 `None` 不改变既有外观）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccessoryKind {
    /// 不佩戴额外配饰。
    #[default]
    None,
    /// 温润酒红小蝴蝶结领结（颈部槽位）。
    Bowtie,
    /// 暖冬针织小围巾（颈部槽位，佩戴时自动软遮挡默认项圈）。
    Scarf,
    /// 夏日编织小草帽（头顶槽位，随歪头微动）。
    StrawHat,
    /// 耳侧奶油金小星星发夹（耳侧槽位，随左右朝向镜像）。
    StarClip,
    /// 玳瑁暖金圆框眼镜（面部槽位，贴合双眼随歪头微动）。
    Glasses,
    /// 平安夜绒红圣诞帽（头顶槽位，与夏日草帽互斥，可与围巾/领结/眼镜/发夹自由混搭）。
    SantaHat,
}

/// 全部配饰枚举表（含 `None`，供 CLI 校验与遍历测试共用）。
pub const ACCESSORIES: [AccessoryKind; 7] = [
    AccessoryKind::None,
    AccessoryKind::Bowtie,
    AccessoryKind::Scarf,
    AccessoryKind::StrawHat,
    AccessoryKind::StarClip,
    AccessoryKind::Glasses,
    AccessoryKind::SantaHat,
];

/// 可实际佩戴的配饰规范顺序（不含 `None`，决定位掩码次序与规范序列化顺序）。
pub const EQUIPPABLE_ACCESSORIES: [AccessoryKind; 6] = [
    AccessoryKind::Bowtie,
    AccessoryKind::Scarf,
    AccessoryKind::StrawHat,
    AccessoryKind::StarClip,
    AccessoryKind::Glasses,
    AccessoryKind::SantaHat,
];

impl AccessoryKind {
    /// 从配置或命令行字符串解析配饰类型（忽略前后空白与大小写，兼容连字符与下划线）。
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "none" => Some(Self::None),
            "bowtie" => Some(Self::Bowtie),
            "scarf" => Some(Self::Scarf),
            "straw-hat" | "straw_hat" | "strawhat" => Some(Self::StrawHat),
            "star-clip" | "star_clip" | "starclip" => Some(Self::StarClip),
            "glasses" | "round-glasses" | "round_glasses" => Some(Self::Glasses),
            "santa-hat" | "santa_hat" | "santahat" => Some(Self::SantaHat),
            _ => None,
        }
    }

    /// 规范化稳定标识字符串（用于 CLI、设置与日志）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bowtie => "bowtie",
            Self::Scarf => "scarf",
            Self::StrawHat => "straw-hat",
            Self::StarClip => "star-clip",
            Self::Glasses => "glasses",
            Self::SantaHat => "santa-hat",
        }
    }

    /// 面向用户的中文配饰名称。
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::None => "无配饰",
            Self::Bowtie => "酒红领结",
            Self::Scarf => "暖冬围巾",
            Self::StrawHat => "夏日草帽",
            Self::StarClip => "星光发夹",
            Self::Glasses => "圆框眼镜",
            Self::SantaHat => "圣诞帽",
        }
    }

    /// 配饰所占用的身体槽位位掩码。
    pub const fn slots(self) -> AccessorySlot {
        match self {
            Self::None => AccessorySlot::NONE,
            Self::Bowtie | Self::Scarf => AccessorySlot::NECK,
            Self::StrawHat | Self::SantaHat => AccessorySlot::HEAD_TOP,
            Self::StarClip => AccessorySlot::EAR_SIDE,
            Self::Glasses => AccessorySlot::FACE,
        }
    }

    /// 佩戴该配饰时是否应软遮挡默认项圈（如厚围巾遮住细项圈，摘下后自动恢复）。
    pub const fn hides_collar(self) -> bool {
        matches!(self, Self::Scarf)
    }

    const fn bit(self) -> u16 {
        match self {
            Self::None => 0,
            Self::Bowtie => 1 << 0,
            Self::Scarf => 1 << 1,
            Self::StrawHat => 1 << 2,
            Self::StarClip => 1 << 3,
            Self::Glasses => 1 << 4,
            Self::SantaHat => 1 << 5,
        }
    }
}

/// 零分配 `Copy` 多槽位配饰集合（内部以位掩码表示，支持跨部位同时混搭）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccessorySet(u16);

impl AccessorySet {
    /// 空配饰集合（未佩戴任何配饰）。
    pub const EMPTY: Self = Self(0);

    /// 从单个配饰构造集合（`None` 对应 `EMPTY`）。
    pub const fn from_single(kind: AccessoryKind) -> Self {
        Self(kind.bit())
    }

    /// 当前是否未佩戴任何配饰。
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 当前是否佩戴了指定配饰。
    pub const fn contains(self, kind: AccessoryKind) -> bool {
        let b = kind.bit();
        b != 0 && (self.0 & b) != 0
    }

    /// 汇总当前所有已佩戴配饰占用的身体槽位。
    pub const fn occupied_slots(self) -> AccessorySlot {
        let mut mask = 0u8;
        let mut i = 0;
        while i < EQUIPPABLE_ACCESSORIES.len() {
            let kind = EQUIPPABLE_ACCESSORIES[i];
            if self.contains(kind) {
                mask |= kind.slots().bits();
            }
            i += 1;
        }
        AccessorySlot(mask)
    }

    /// 当前混搭中是否存在需要软遮挡默认项圈的配饰（例如暖冬围巾）。
    pub const fn hides_collar(self) -> bool {
        let mut i = 0;
        while i < EQUIPPABLE_ACCESSORIES.len() {
            let kind = EQUIPPABLE_ACCESSORIES[i];
            if self.contains(kind) && kind.hides_collar() {
                return true;
            }
            i += 1;
        }
        false
    }

    /// 是否佩戴了任意颈部配饰。
    pub const fn has_neck(self) -> bool {
        self.occupied_slots().intersects(AccessorySlot::NECK)
    }

    /// 是否佩戴了任意头部/耳侧/面部配饰。
    pub const fn has_head(self) -> bool {
        self.occupied_slots().intersects(
            AccessorySlot::HEAD_TOP
                .union(AccessorySlot::EAR_SIDE)
                .union(AccessorySlot::FACE),
        )
    }

    /// 佩戴指定配饰：自动顶替与该配饰 `slots()` 重叠的已穿戴件，不干扰其他槽位。
    pub const fn equip(self, kind: AccessoryKind) -> Self {
        let target_slots = kind.slots();
        if target_slots.is_empty() {
            return self;
        }
        let cleared = self.clear_slot(target_slots);
        Self(cleared.0 | kind.bit())
    }

    /// 摘下指定配饰。
    pub const fn unequip(self, kind: AccessoryKind) -> Self {
        Self(self.0 & !kind.bit())
    }

    /// 清空与 `slot` 有交集的所有配饰。
    pub const fn clear_slot(self, slot: AccessorySlot) -> Self {
        if slot.is_empty() {
            return self;
        }
        let mut bits = self.0;
        let mut i = 0;
        while i < EQUIPPABLE_ACCESSORIES.len() {
            let kind = EQUIPPABLE_ACCESSORIES[i];
            if (bits & kind.bit()) != 0 && kind.slots().intersects(slot) {
                bits &= !kind.bit();
            }
            i += 1;
        }
        Self(bits)
    }

    /// 切换指定配饰开关：已佩戴则摘下，未佩戴则佩戴并顶替同槽位冲突件。
    pub const fn toggle(self, kind: AccessoryKind) -> Self {
        if self.contains(kind) {
            self.unequip(kind)
        } else {
            self.equip(kind)
        }
    }

    /// 按规范顺序迭代所有已佩戴配饰。
    pub fn iter(self) -> impl Iterator<Item = AccessoryKind> {
        EQUIPPABLE_ACCESSORIES
            .into_iter()
            .filter(move |&kind| self.contains(kind))
    }

    /// 当前颈部槽位佩戴的配饰（未佩戴时返回 `AccessoryKind::None`）。
    pub const fn neck(self) -> AccessoryKind {
        if self.contains(AccessoryKind::Bowtie) {
            AccessoryKind::Bowtie
        } else if self.contains(AccessoryKind::Scarf) {
            AccessoryKind::Scarf
        } else {
            AccessoryKind::None
        }
    }

    /// 兼容旧单槽位接口的主配饰（按规范顺序取第一个，空集返回 `AccessoryKind::None`）。
    pub const fn primary(self) -> AccessoryKind {
        let mut i = 0;
        while i < EQUIPPABLE_ACCESSORIES.len() {
            let kind = EQUIPPABLE_ACCESSORIES[i];
            if self.contains(kind) {
                return kind;
            }
            i += 1;
        }
        AccessoryKind::None
    }

    /// 序列化为规范键名数组（空集返回空 `Vec`）。
    pub fn to_keys(self) -> Vec<String> {
        self.iter().map(|k| k.as_str().to_string()).collect()
    }

    /// 序列化为逗号分隔字符串（空集返回 `"none"`，单件返回规范键名，多件以 `,` 连接）。
    pub fn to_csv(self) -> String {
        let keys = self.to_keys();
        if keys.is_empty() {
            AccessoryKind::None.as_str().to_string()
        } else {
            keys.join(",")
        }
    }

    /// 从键名数组宽容构造集合（忽略未知项与 `"none"`，同槽位冲突按后者覆盖）。
    pub fn from_keys<S: AsRef<str>>(keys: impl IntoIterator<Item = S>) -> Self {
        let mut set = Self::EMPTY;
        for raw in keys {
            if let Some(kind) = AccessoryKind::parse_str(raw.as_ref())
                && kind != AccessoryKind::None
            {
                set = set.equip(kind);
            }
        }
        set
    }

    /// 严格解析逗号分隔配饰列表（供 CLI `--accessory` 与设置补丁使用）；遇未知名称返回 `Err(raw_token)`。
    pub fn parse_csv(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self::EMPTY);
        }
        let mut set = Self::EMPTY;
        for part in trimmed.split(',') {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            let Some(kind) = AccessoryKind::parse_str(token) else {
                return Err(token.to_string());
            };
            if kind != AccessoryKind::None {
                set = set.equip(kind);
            }
        }
        Ok(set)
    }

    /// 面向用户的中文混搭展示文案（空集为 `"无配饰"`，多件以 `" + "` 连接）。
    pub fn label_zh(self) -> String {
        let labels: Vec<&'static str> = self.iter().map(AccessoryKind::label_zh).collect();
        if labels.is_empty() {
            AccessoryKind::None.label_zh().to_string()
        } else {
            labels.join(" + ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessory_kind_parses_and_roundtrips_with_chinese_labels() {
        for kind in ACCESSORIES {
            assert_eq!(AccessoryKind::parse_str(kind.as_str()), Some(kind));
            assert!(!kind.label_zh().is_empty());
        }
        assert_eq!(
            AccessoryKind::parse_str("  STAR_CLIP "),
            Some(AccessoryKind::StarClip)
        );
        assert_eq!(
            AccessoryKind::parse_str("strawhat"),
            Some(AccessoryKind::StrawHat)
        );
        assert_eq!(
            AccessoryKind::parse_str("round_glasses"),
            Some(AccessoryKind::Glasses)
        );
        assert_eq!(AccessoryKind::parse_str(""), Some(AccessoryKind::None));
        assert_eq!(AccessoryKind::parse_str("crown"), None);
    }

    #[test]
    fn accessory_set_supports_multi_slot_mix_and_replaces_same_slot() {
        let set = AccessorySet::EMPTY
            .equip(AccessoryKind::Bowtie)
            .equip(AccessoryKind::StrawHat)
            .equip(AccessoryKind::StarClip)
            .equip(AccessoryKind::Glasses);
        assert!(set.contains(AccessoryKind::Bowtie));
        assert!(set.contains(AccessoryKind::StrawHat));
        assert!(set.contains(AccessoryKind::StarClip));
        assert!(set.contains(AccessoryKind::Glasses));
        assert!(!set.hides_collar());

        // 同属 NECK 槽位的围巾应自动顶替领结，不干扰头/耳/面槽位，并启用软遮挡项圈
        let swapped = set.equip(AccessoryKind::Scarf);
        assert!(!swapped.contains(AccessoryKind::Bowtie));
        assert!(swapped.contains(AccessoryKind::Scarf));
        assert!(swapped.contains(AccessoryKind::StrawHat));
        assert!(swapped.contains(AccessoryKind::StarClip));
        assert!(swapped.contains(AccessoryKind::Glasses));
        assert!(swapped.hides_collar());
        assert_eq!(swapped.neck(), AccessoryKind::Scarf);

        // 摘下围巾后软遮挡自动恢复
        let no_scarf = swapped.toggle(AccessoryKind::Scarf);
        assert!(!no_scarf.contains(AccessoryKind::Scarf));
        assert!(!no_scarf.hides_collar());
        assert_eq!(no_scarf.neck(), AccessoryKind::None);
    }

    #[test]
    fn accessory_set_csv_roundtrip_and_strict_error() {
        let parsed = AccessorySet::parse_csv("straw-hat, scarf, glasses").unwrap();
        assert_eq!(parsed.to_csv(), "scarf,straw-hat,glasses");
        assert_eq!(parsed.to_keys(), vec!["scarf", "straw-hat", "glasses"]);
        assert_eq!(parsed.label_zh(), "暖冬围巾 + 夏日草帽 + 圆框眼镜");

        assert_eq!(
            AccessorySet::parse_csv("none").unwrap(),
            AccessorySet::EMPTY
        );
        assert_eq!(AccessorySet::parse_csv("").unwrap(), AccessorySet::EMPTY);
        assert_eq!(AccessorySet::EMPTY.to_csv(), "none");
        assert_eq!(
            AccessorySet::parse_csv("bowtie,scarf").unwrap(),
            AccessorySet::from_single(AccessoryKind::Scarf)
        );
        assert_eq!(AccessorySet::parse_csv("scarf,crown").unwrap_err(), "crown");
    }

    #[test]
    fn santa_hat_replaces_straw_hat_and_mixes_with_other_slots() {
        assert_eq!(
            AccessoryKind::parse_str("santa-hat"),
            Some(AccessoryKind::SantaHat)
        );
        assert_eq!(
            AccessoryKind::parse_str("SANTA_HAT"),
            Some(AccessoryKind::SantaHat)
        );
        assert_eq!(AccessoryKind::SantaHat.slots(), AccessorySlot::HEAD_TOP);

        let set = AccessorySet::EMPTY
            .equip(AccessoryKind::Scarf)
            .equip(AccessoryKind::StrawHat)
            .equip(AccessoryKind::Glasses)
            .equip(AccessoryKind::StarClip);
        let xmas = set.equip(AccessoryKind::SantaHat);
        assert!(
            !xmas.contains(AccessoryKind::StrawHat),
            "圣诞帽应顶替同槽位草帽"
        );
        assert!(xmas.contains(AccessoryKind::SantaHat));
        assert!(xmas.contains(AccessoryKind::Scarf));
        assert!(xmas.contains(AccessoryKind::Glasses));
        assert!(xmas.contains(AccessoryKind::StarClip));
        assert_eq!(xmas.to_csv(), "scarf,star-clip,glasses,santa-hat");

        let back = xmas.equip(AccessoryKind::StrawHat);
        assert!(!back.contains(AccessoryKind::SantaHat));
        assert!(back.contains(AccessoryKind::StrawHat));
    }
}

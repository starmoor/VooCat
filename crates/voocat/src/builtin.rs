//! 内置 mod：跟着 exe 一起发的默认内容。用户可以用同 id 的 mod 盖掉，也可以用 `voocat mod disable` 停掉。
//! 源文件在 `crates/voocat/builtin/<id>/`，编译时原样嵌进来，改了要重新编译。

use whisker_mod::BundledMod;

/// 猫的默认台词。内核只决定什么时候想说话、想说的是哪一类，话在这里。
pub const DEFAULT_LINES: BundledMod = BundledMod {
    id: "default-lines",
    manifest: include_str!("../builtin/default-lines/mod.toml"),
    entry: include_str!("../builtin/default-lines/init.lua"),
};

pub fn all() -> &'static [BundledMod] {
    &[DEFAULT_LINES]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_mod_is_well_formed() {
        for bundled in all() {
            let manifest =
                whisker_mod::Manifest::parse(bundled.manifest).expect("内置 mod 的清单要能读");
            assert_eq!(manifest.id, bundled.id);
            assert_eq!(manifest.entry, "init.lua");
            assert!(whisker_mod::manifest::is_safe_id(bundled.id));
        }
    }
}

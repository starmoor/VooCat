//! 平安夜限定隐藏菜单与圣诞彩蛋状态机：12/24–12/26 自动浮现、全年聊天暗号解锁、6 项圣诞互动与氛围无损还原。

use std::io;

use whisker_core::{
    event::{Event, TreatKind},
    gaze::CoverPhase,
    time::{LocalDay, MonoMs, local_parts},
};
use whisker_render::{
    AccessoryKind, AccessorySet,
    cat::{
        CelebrationFxSpec, MoodSparkKind, MoodSparkSpec, RestCupSpec, WeatherFxKind, WeatherFxStyle,
    },
    scene::{ChristmasTreeOverlay, WeatherOverlay},
};

use super::{App, ContextAction, check_label};

/// 隐藏子菜单名称（兼容 Win7 微软雅黑，不使用彩色 Emoji）。
pub(super) const XMAS_MENU_GROUP: &str = "★ 平安夜秘密";
const CELEBRATION_MS: u64 = 3_200;
const COCOA_CUP_MS: u64 = 5_000;
const CARD_SPARK_MS: u64 = 3_200;

/// 平安夜隐藏彩蛋的运行时瞬态状态（不污染持久化设置与日常菜单，默认全关保 0-diff）。
#[derive(Debug, Clone, Default)]
pub(in crate::runtime) struct ChristmasEggState {
    /// 非圣诞季经「聊一句…」暗号解锁本次运行的隐藏菜单。
    pub(in crate::runtime) unlocked_by_secret: bool,
    /// 是否正在桌面摆出迷你圣诞树。
    pub(in crate::runtime) tree_visible: bool,
    /// 是否开启平安夜独立飘雪层（复用 `WeatherFxKind::Snow`）。
    pub(in crate::runtime) snow_enabled: bool,
    /// 「平安夜氛围全开」前记录的原配饰组合，用于「恢复日常」无损还原。
    pub(in crate::runtime) saved_accessories: Option<AccessorySet>,
    /// 惊喜袜累计抽取次数。
    pub(in crate::runtime) stocking_draw_count: u64,
    /// 拆惊喜袜彩屑特效窗口 `(start, end, seed)`。
    pub(in crate::runtime) active_celebration: Option<(MonoMs, MonoMs, u32)>,
    /// 拆出热可可时的 `RestCupSpec` 展示窗口 `(start, end)`。
    pub(in crate::runtime) active_cocoa: Option<(MonoMs, MonoMs)>,
    /// 拆出猫星平安夜贺卡时的 `MoodSparkSpec` 展示窗口 `(start, end)`。
    pub(in crate::runtime) active_card_spark: Option<(MonoMs, MonoMs)>,
}

/// 组装右键菜单时所需的只读平安夜开关快照。
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::runtime) struct ChristmasMenuSnapshot {
    pub(super) visible: bool,
    pub(super) santa_hat_on: bool,
    pub(super) tree_on: bool,
    pub(super) snow_on: bool,
    pub(super) ambience_on: bool,
}

impl ChristmasEggState {
    /// 当前是否处于「平安夜氛围全开」状态。
    pub(in crate::runtime) fn is_ambience_active(&self, accessories: AccessorySet) -> bool {
        self.saved_accessories.is_some()
            || (accessories.contains(AccessoryKind::SantaHat)
                && self.tree_visible
                && self.snow_enabled)
    }

    /// 计算迷你圣诞树场景叠层（关闭时返回 `None`，严格 0-diff）。
    pub(in crate::runtime) fn tree_overlay(&self, now: MonoMs) -> Option<ChristmasTreeOverlay> {
        if !self.tree_visible {
            return None;
        }
        let phase = ((now.0 as f32 / 1000.0) / 3.6).rem_euclid(1.0);
        Some(ChristmasTreeOverlay::new(phase))
    }

    /// 计算平安夜独立飘雪层（复用 `WeatherFxKind::Snow`，关闭时返回 `None`）。
    pub(in crate::runtime) fn snow_overlay(&self, now: MonoMs) -> Option<WeatherOverlay> {
        if !self.snow_enabled {
            return None;
        }
        let phase = ((now.0 as f32 / 1000.0) / 4.8).rem_euclid(1.0);
        Some(WeatherOverlay {
            style: WeatherFxStyle::new(WeatherFxKind::Snow, phase).with_intensity(0.88),
        })
    }

    /// 计算拆惊喜袜彩屑特效（超时自动回落 `None`）。
    pub(in crate::runtime) fn celebration_overlay(&self, now: MonoMs) -> Option<CelebrationFxSpec> {
        let (start, end, seed) = self.active_celebration?;
        let (phase, intensity) = window_progress(now, start, end)?;
        Some(CelebrationFxSpec::new(phase, seed).with_intensity(intensity))
    }

    /// 计算拆出热可可时的温热杯叠层（超时自动回落 `None`）。
    pub(in crate::runtime) fn cocoa_overlay(&self, now: MonoMs) -> Option<RestCupSpec> {
        let (start, end) = self.active_cocoa?;
        let (phase, intensity) = window_progress(now, start, end)?;
        Some(RestCupSpec::new(phase).with_intensity(intensity))
    }

    /// 计算拆出猫星贺卡时的微光叠层（超时自动回落 `None`）。
    pub(in crate::runtime) fn card_spark_overlay(&self, now: MonoMs) -> Option<MoodSparkSpec> {
        let (start, end) = self.active_card_spark?;
        let (phase, intensity) = window_progress(now, start, end)?;
        Some(MoodSparkSpec::new(MoodSparkKind::Affection, phase).with_intensity(intensity))
    }
}

fn window_progress(now: MonoMs, start: MonoMs, end: MonoMs) -> Option<(f32, f32)> {
    if now.0 < start.0 || now.0 >= end.0 || end.0 <= start.0 {
        return None;
    }
    let span = (end.0 - start.0) as f32;
    let elapsed = (now.0 - start.0) as f32;
    let phase = (elapsed / span).clamp(0.0, 1.0);
    let fade_in = (phase / 0.14).clamp(0.0, 1.0);
    let fade_out = ((1.0 - phase) / 0.22).clamp(0.0, 1.0);
    let intensity = fade_in.min(fade_out).clamp(0.0, 1.0);
    (intensity > 0.01).then_some((phase, intensity))
}

/// 判定本地日是否落在平安夜/圣诞季（每年 12 月 24 日–12 月 26 日）。
pub(in crate::runtime) const fn is_christmas_season(day: LocalDay) -> bool {
    let md = day.0 % 10_000;
    md >= 1224 && md <= 1226
}

/// 判定聊天内容是否命中平安夜/圣诞暗号（`平安夜` / `圣诞` / 大小写不敏感 `merry christmas`）。
pub(in crate::runtime) fn contains_christmas_secret(text: &str) -> bool {
    text.contains("平安夜")
        || text.contains("圣诞")
        || text.to_ascii_lowercase().contains("merry christmas")
}

/// 若已到圣诞季或暗号解锁，向右键菜单追加「★ 平安夜秘密」二级子菜单（6 项功能）。
pub(super) fn append_christmas_menu(
    items: &mut Vec<(String, Option<ContextAction>)>,
    snap: ChristmasMenuSnapshot,
) {
    if !snap.visible {
        return;
    }
    let ambience_label = if snap.ambience_on {
        "恢复日常"
    } else {
        "平安夜氛围全开"
    };
    items.extend([
        (
            format!(
                "{XMAS_MENU_GROUP}\t{}",
                check_label(snap.santa_hat_on, "戴上圣诞帽")
            ),
            Some(ContextAction::XmasToggleSantaHat),
        ),
        (
            format!(
                "{XMAS_MENU_GROUP}\t{}",
                check_label(snap.tree_on, "摆出迷你圣诞树")
            ),
            Some(ContextAction::XmasToggleTree),
        ),
        (
            format!(
                "{XMAS_MENU_GROUP}\t{}",
                check_label(snap.snow_on, "❄ 平安夜飘雪")
            ),
            Some(ContextAction::XmasToggleSnow),
        ),
        (
            format!("{XMAS_MENU_GROUP}\t拆圣诞惊喜袜"),
            Some(ContextAction::XmasOpenStocking),
        ),
        (
            format!("{XMAS_MENU_GROUP}\t{ambience_label}"),
            Some(ContextAction::XmasToggleAmbience),
        ),
        (
            format!("{XMAS_MENU_GROUP}\t拍一张平安夜留念贴纸"),
            Some(ContextAction::XmasExportSticker),
        ),
    ]);
}

impl App {
    /// 判断当前运行实例是否应展示「★ 平安夜秘密」隐藏子菜单。
    pub(in crate::runtime) fn is_christmas_menu_visible(&self, now: MonoMs) -> bool {
        if self.christmas.unlocked_by_secret {
            return true;
        }
        let offset = self.local_offset(now);
        let (today, _) = local_parts(self.clock.unix(), offset);
        is_christmas_season(today)
    }

    /// 采集当前右键菜单所需的平安夜开关快照。
    pub(super) fn christmas_menu_snapshot(&self, now: MonoMs) -> ChristmasMenuSnapshot {
        let visible = self.is_christmas_menu_visible(now);
        ChristmasMenuSnapshot {
            visible,
            santa_hat_on: self.look.accessories.contains(AccessoryKind::SantaHat),
            tree_on: self.christmas.tree_visible,
            snow_on: self.christmas.snow_enabled,
            ambience_on: self.christmas.is_ambience_active(self.look.accessories),
        }
    }

    /// 通过聊天暗号解锁本次运行的平安夜隐藏菜单并说出彩蛋气泡（无论是否配置大模型）。
    pub(in crate::runtime) fn unlock_christmas_secret(&mut self, now: MonoMs) {
        let first_time = !self.christmas.unlocked_by_secret;
        self.christmas.unlocked_by_secret = true;
        self.park_active_reminder();
        let line = if first_time {
            "嘘——暗号对上啦！右键菜单里多出了「★ 平安夜秘密」，快去看看喵～"
        } else {
            "平安夜快乐喵！「★ 平安夜秘密」一直藏在右键菜单里等你呢"
        };
        self.logger.info("xmas", "已通过聊天暗号解锁平安夜隐藏菜单");
        self.say_if_unmasked(line.to_string(), now, 4_500);
    }

    /// 分发「★ 平安夜秘密」6 项菜单动作；未命中时返回 `Ok(false)`。
    pub(super) fn handle_christmas_action(
        &mut self,
        action: ContextAction,
        now: MonoMs,
    ) -> io::Result<bool> {
        match action {
            ContextAction::XmasToggleSantaHat => {
                self.look.accessories = self.look.accessories.toggle(AccessoryKind::SantaHat);
                let msg = if self.look.accessories.contains(AccessoryKind::SantaHat) {
                    "戴上绒红圣诞帽啦，毛球一晃一晃的喵"
                } else {
                    "摘下圣诞帽，先收进冬日衣柜里"
                };
                self.say_menu_note(msg.to_string(), now, 3_000);
            }
            ContextAction::XmasToggleTree => {
                self.christmas.tree_visible = !self.christmas.tree_visible;
                let msg = if self.christmas.tree_visible {
                    "叮咚！迷你圣诞树摆好啦，小彩灯一闪一闪陪你过平安夜喵"
                } else {
                    "迷你圣诞树先收好啦，明年平安夜再见"
                };
                self.say_menu_note(msg.to_string(), now, 3_200);
            }
            ContextAction::XmasToggleSnow => {
                self.christmas.snow_enabled = !self.christmas.snow_enabled;
                let msg = if self.christmas.snow_enabled {
                    "❄ 桌角飘起平安夜小雪啦，窝在键盘旁真暖和"
                } else {
                    "平安夜小雪先停一会儿啦"
                };
                self.say_menu_note(msg.to_string(), now, 3_000);
            }
            ContextAction::XmasOpenStocking => {
                self.open_christmas_stocking(now, None)?;
            }
            ContextAction::XmasToggleAmbience => {
                self.toggle_christmas_ambience(now);
            }
            ContextAction::XmasExportSticker => match self.export_transparent_sticker(now) {
                Ok(Some(path)) => {
                    self.logger
                        .info("xmas", &format!("已导出平安夜留念贴纸：{}", path.display()));
                    self.say_menu_note(
                        "咔嚓！平安夜留念贴纸已保存到 stickers 文件夹".to_string(),
                        now,
                        3_400,
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    self.logger
                        .warn("xmas", &format!("导出平安夜留念贴纸失败：{e}"));
                    self.say_menu_note("留念贴纸保存失败，请稍后再试".to_string(), now, 3_200);
                }
            },
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 拆圣诞惊喜袜：播放彩屑特效并随机抽出 4 种小惊喜之一（测试可传 `forced_slot` 覆盖分支）。
    pub(in crate::runtime) fn open_christmas_stocking(
        &mut self,
        now: MonoMs,
        forced_slot: Option<usize>,
    ) -> io::Result<()> {
        let count = self.christmas.stocking_draw_count;
        self.christmas.stocking_draw_count = count.saturating_add(1);
        let seed = count
            .wrapping_mul(37)
            .wrapping_add(now.0.wrapping_mul(13))
            .wrapping_add(1224) as u32;
        self.christmas.active_celebration =
            Some((now, MonoMs(now.0.saturating_add(CELEBRATION_MS)), seed));

        let slot = forced_slot.unwrap_or((seed as usize) % 4) % 4;
        match slot {
            0 => {
                self.look.accessories = self
                    .look
                    .accessories
                    .equip(AccessoryKind::SantaHat)
                    .equip(AccessoryKind::Scarf);
                self.say_menu_note(
                    "拆出圣诞暖冬穿搭！圣诞帽配暖冬围巾，暖烘烘过平安夜喵".to_string(),
                    now,
                    3_800,
                );
            }
            1 => {
                self.christmas.active_cocoa =
                    Some((now, MonoMs(now.0.saturating_add(COCOA_CUP_MS))));
                self.say_menu_note(
                    "拆出一杯热可可！趁热捧在手心里暖暖手吧喵".to_string(),
                    now,
                    3_800,
                );
            }
            2 => {
                if !self.world.is_onboarding()
                    && !self.world.is_departing()
                    && !self.world.perception().password_focus
                    && self.world.cover_phase() == CoverPhase::Off
                {
                    self.world.note_mono(now);
                    self.feed(vec![Event::FeedTreat(TreatKind::Fish)])?;
                }
                self.say_menu_note(
                    "拆出圣诞小鱼干加餐！咔嚓咔嚓今晚最幸福喵".to_string(),
                    now,
                    3_800,
                );
            }
            _ => {
                self.christmas.active_card_spark =
                    Some((now, MonoMs(now.0.saturating_add(CARD_SPARK_MS))));
                self.say_menu_note(
                    "拆出猫星平安夜贺卡：愿你今晚睡个暖暖的好觉，平安夜快乐喵".to_string(),
                    now,
                    4_200,
                );
            }
        }
        Ok(())
    }

    /// 一键「平安夜氛围全开 / 恢复日常」：开启时保存原配饰组合，恢复时无损还原并收起圣诞树与飘雪。
    pub(in crate::runtime) fn toggle_christmas_ambience(&mut self, now: MonoMs) {
        if self.christmas.is_ambience_active(self.look.accessories) {
            self.christmas.tree_visible = false;
            self.christmas.snow_enabled = false;
            if let Some(prev) = self.christmas.saved_accessories.take() {
                self.look.accessories = prev;
            } else {
                self.look.accessories = self.look.accessories.unequip(AccessoryKind::SantaHat);
            }
            self.say_menu_note("已恢复日常，圣诞树与小雪都收好啦".to_string(), now, 3_200);
        } else {
            if self.christmas.saved_accessories.is_none() {
                self.christmas.saved_accessories = Some(self.look.accessories);
            }
            self.look.accessories = self.look.accessories.equip(AccessoryKind::SantaHat);
            self.christmas.tree_visible = true;
            self.christmas.snow_enabled = true;
            self.say_menu_note(
                "★ 平安夜氛围全开！圣诞帽、迷你圣诞树和小雪都就位啦喵".to_string(),
                now,
                3_600,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{
        menu::{CompanionMenuState, build_context_menu_with},
        tests::{app, monitors},
    };
    use crate::settings::AppSettings;
    use whisker_core::{geom::Point, pomodoro::Pomodoro};

    #[test]
    fn christmas_season_window_matches_dec_24_to_26_only() {
        assert!(!is_christmas_season(LocalDay(20_261_223)));
        assert!(is_christmas_season(LocalDay(20_261_224)));
        assert!(is_christmas_season(LocalDay(20_261_225)));
        assert!(is_christmas_season(LocalDay(20_261_226)));
        assert!(!is_christmas_season(LocalDay(20_261_227)));
        assert!(!is_christmas_season(LocalDay(20_260_101)));
        assert!(!is_christmas_season(LocalDay(20_261_124)));
    }

    #[test]
    fn christmas_secret_phrase_matches_zh_and_case_insensitive_en() {
        assert!(contains_christmas_secret("祝你平安夜快乐"));
        assert!(contains_christmas_secret("圣诞老人来啦"));
        assert!(contains_christmas_secret("Merry Christmas!"));
        assert!(contains_christmas_secret("mErRy ChRiStMaS 喵"));
        assert!(!contains_christmas_secret("今天天气不错"));
        assert!(!contains_christmas_secret("happy new year"));
    }

    #[test]
    fn menu_hidden_normally_and_shows_six_win7_safe_items_when_visible() {
        let settings = AppSettings::default();
        let idle = Pomodoro::default().status(MonoMs(0));
        let hidden = build_context_menu_with(
            &settings,
            &idle,
            CompanionMenuState::default(),
            false,
            false,
            ChristmasMenuSnapshot::default(),
        );
        assert!(
            hidden
                .iter()
                .all(|(label, _)| !label.contains(XMAS_MENU_GROUP)),
            "平时不得暴露平安夜隐藏菜单"
        );

        let shown = build_context_menu_with(
            &settings,
            &idle,
            CompanionMenuState::default(),
            false,
            false,
            ChristmasMenuSnapshot {
                visible: true,
                santa_hat_on: false,
                tree_on: false,
                snow_on: false,
                ambience_on: false,
            },
        );
        let xmas_items: Vec<_> = shown
            .iter()
            .filter(|(label, _)| label.starts_with(XMAS_MENU_GROUP))
            .collect();
        assert_eq!(xmas_items.len(), 6, "隐藏子菜单应包含 6 项功能");
        for (label, _) in &xmas_items {
            assert!(
                label.chars().all(|c| (c as u32) < 0x1_F000),
                "Win7 兼容菜单禁止彩色 Emoji：{label}"
            );
        }
        // 确认隐藏子菜单紧跟在「我的猫咪…」之后
        let profile_idx = shown
            .iter()
            .position(|(label, _)| label == "我的猫咪…")
            .unwrap();
        assert!(shown[profile_idx + 1].0.starts_with(XMAS_MENU_GROUP));
    }

    #[test]
    fn ambience_toggle_saves_and_restores_original_accessories_losslessly() {
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        let orig = AccessorySet::EMPTY
            .equip(AccessoryKind::StrawHat)
            .equip(AccessoryKind::Glasses);
        app.look.accessories = orig;
        let now = MonoMs(5_000);

        app.toggle_christmas_ambience(now);
        assert!(app.look.accessories.contains(AccessoryKind::SantaHat));
        assert!(!app.look.accessories.contains(AccessoryKind::StrawHat));
        assert!(app.look.accessories.contains(AccessoryKind::Glasses));
        assert!(app.christmas.tree_visible);
        assert!(app.christmas.snow_enabled);
        assert!(app.christmas.is_ambience_active(app.look.accessories));

        app.toggle_christmas_ambience(MonoMs(6_000));
        assert_eq!(app.look.accessories, orig, "恢复日常应无损还原原配饰组合");
        assert!(!app.christmas.tree_visible);
        assert!(!app.christmas.snow_enabled);
        assert!(!app.christmas.is_ambience_active(app.look.accessories));
    }

    #[test]
    fn stocking_covers_all_four_surprises_and_secret_unlock_works_without_llm() {
        let (mut app, _rx) = app(monitors(), Point::new(0, 0), None);
        assert!(app.brain.is_none());
        let now = MonoMs(10_000);

        // 暗号解锁（无大模型时也生效）
        app.unlock_christmas_secret(now);
        assert!(app.is_christmas_menu_visible(now));
        assert!(app.world.speech(now).is_some());

        // 惊喜 0：圣诞暖冬穿搭
        app.open_christmas_stocking(now, Some(0)).unwrap();
        assert!(app.look.accessories.contains(AccessoryKind::SantaHat));
        assert!(app.look.accessories.contains(AccessoryKind::Scarf));
        assert!(
            app.christmas
                .celebration_overlay(MonoMs(now.0 + 400))
                .is_some()
        );

        // 惊喜 1：热可可
        app.open_christmas_stocking(MonoMs(11_000), Some(1))
            .unwrap();
        assert!(app.christmas.cocoa_overlay(MonoMs(11_500)).is_some());
        assert!(app.christmas.cocoa_overlay(MonoMs(20_000)).is_none());

        // 惊喜 2：小鱼干加餐
        app.open_christmas_stocking(MonoMs(12_000), Some(2))
            .unwrap();

        // 惊喜 3：猫星平安夜贺卡
        app.open_christmas_stocking(MonoMs(13_000), Some(3))
            .unwrap();
        assert!(app.christmas.card_spark_overlay(MonoMs(13_400)).is_some());
        assert!(app.christmas.card_spark_overlay(MonoMs(20_000)).is_none());
    }
}

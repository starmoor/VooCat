//! 运行时显示器热插拔重排、档案读写与提醒重载驱动方法。

use super::*;

impl App {
    /// 显示器分辨率或缩放变了。手里的显示器列表是启动时抄的，先重新枚举再布局，
    /// 否则窗口还按旧的工作区被夹着，分辨率变小后可能整只留在屏幕外。
    pub(in crate::runtime) fn monitors_changed(&mut self) -> io::Result<()> {
        match self.platform.monitors() {
            Ok(list) if !list.is_empty() => self.monitors = list,
            Ok(_) => self.logger.warn("run", "显示器一枚都没有，沿用原来的列表"),
            Err(e) => self
                .logger
                .warn("run", &format!("重新枚举显示器失败，沿用原来的列表：{e}")),
        }
        self.follow_monitor(true)
    }

    /// 计算当前生效的总缩放倍率（系统 DPI × 用户设置的小猫大小倍率；命令行 `--scale` 锁定时保持锁定值）。
    pub(in crate::runtime) fn effective_scale(&self) -> f32 {
        if self.scale_pinned {
            return self.scale;
        }
        let base_dpi = match self.surface.as_ref() {
            Some(surface) => surface.dpi_scale(),
            None => 1.0,
        };
        let dpi = if base_dpi.is_finite() && base_dpi > 0.0 {
            base_dpi
        } else {
            1.0
        };
        let pet_mul = whisker_platform::settings::pet_scale_factor(self.settings.pet_scale_pct);
        whisker_core::geom::safe_scale(dpi * pet_mul)
    }

    /// 窗口挪了之后看它是否换了显示器，或者所在显示器的 DPI / 用户小猫大小设置变了。
    /// `force` 为真时即使都没变也重新布局，显示器或小猫大小变了的时候用。
    pub(in crate::runtime) fn follow_monitor(&mut self, force: bool) -> io::Result<()> {
        let center = self.world.rect().center();
        let index = Monitor::index_containing(&self.monitors, center)
            .unwrap_or_else(|| self.monitor.min(self.monitors.len().saturating_sub(1)));
        let target_scale = self.effective_scale();
        let scale_changed = !self.scale_pinned
            && target_scale.is_finite()
            && target_scale > 0.0
            && (target_scale - self.scale).abs() > 0.01;
        if index == self.monitor && !scale_changed && !force {
            return Ok(());
        }
        self.monitor = index;
        if scale_changed {
            let prev_scale = self.scale;
            let prev_rect = self.world.rect();
            self.scale = target_scale;
            // 跨不同缩放的显示器拖拽时，按新旧倍率等比换算锚点，避免窗口相对光标跳变；
            // 非拖拽时（例如在设置里调整小猫大小）锚定脚底中心点，让小猫原地变大/变小不悬空。
            if let Some((ax, ay)) = self.drag_anchor
                && prev_scale > 0.0
            {
                let ratio = target_scale / prev_scale;
                self.drag_anchor = Some((
                    (ax as f32 * ratio).round() as i32,
                    (ay as f32 * ratio).round() as i32,
                ));
            } else if prev_scale > 0.0 {
                let ratio = target_scale / prev_scale;
                let new_w = (prev_rect.w as f32 * ratio).round() as i32;
                let new_h = (prev_rect.h as f32 * ratio).round() as i32;
                let foot_x = prev_rect.x + prev_rect.w / 2;
                let foot_y = prev_rect.y + prev_rect.h;
                let work = self
                    .monitors
                    .get(index)
                    .map(|m| m.work)
                    .unwrap_or(self.world.work);
                let mut nx = foot_x - new_w / 2;
                let mut ny = foot_y - new_h;
                if work.w > 0 && work.h > 0 {
                    let max_x = (work.x + work.w - new_w).max(work.x);
                    let max_y = (work.y + work.h - new_h).max(work.y);
                    nx = nx.clamp(work.x, max_x);
                    ny = ny.clamp(work.y, max_y);
                }
                self.world.pos = Point::new(nx, ny);
            }
            self.logger
                .info("run", &format!("缩放变为 {:.2}", target_scale));
        }
        self.relayout()
    }

    /// 把当前的窗口尺寸、可活动范围、头部位置告诉内核。
    pub(in crate::runtime) fn relayout(&mut self) -> io::Result<()> {
        let probe = render_rig(self, &self.world.rig_pose(self.clock.mono()))?;
        let size = Point::new(probe.width as i32, probe.height as i32);
        // 每块屏的工作区都交给内核。可活动范围是它们的并集，猫才能被拖到副屏去；
        // 地面线按窗口所在的那块屏算，否则拖到矮屏上会走到屏幕下面。
        let areas: Vec<Rect> = self
            .monitors
            .iter()
            .map(|m| m.work)
            .filter(|work| work.w > 0 && work.h > 0)
            .collect();
        let work = areas
            .iter()
            .copied()
            .reduce(Rect::union)
            .unwrap_or_default();
        // 头在窗口里的位置：猫那块区域上方还留着放气泡的 96。
        let head_offset = Point::new(
            (HEAD_CENTER.0 * self.scale).round() as i32,
            ((CAT_TOP + HEAD_CENTER.1) * self.scale).round() as i32,
        );
        self.feed(vec![Event::Layout {
            size,
            work,
            areas,
            head_offset,
            scale: self.scale,
        }])
    }

    /// 载入上次的存档。数值与心思进度还原，不在的这段时间猫当成睡了一觉补上；
    /// 电脑重启过的话再补一个开机信号，心思会说早上好。
    /// `pos` 是命令行给的位置，给了就压过存档里的，与开窗时的优先级一致。
    pub(in crate::runtime) fn load_saved(
        &mut self,
        saved: Option<&crate::profile::Profile>,
        pos: Option<(i32, i32)>,
    ) -> io::Result<()> {
        let Some(saved) = saved else {
            return Ok(());
        };
        let mut snapshot = saved.to_snapshot_with_bio(
            self.world.personality(),
            self.world.age_months(),
            self.world.breed(),
            self.world.sex(),
            self.world.metabolic_state(),
            self.world.taste_profile(),
        );
        if let Some((x, y)) = pos {
            snapshot.pos = Point::new(x, y);
        }
        let before = self.world.pos;
        self.world.restore(snapshot);
        self.apply_mod_look();
        // restore 只改内核里的位置，窗口还停在 relayout 放下的地方，比如存档位置在副屏时被夹到主屏边缘。
        // 位置真变了就再布局一次，让 MoveWindow 跟上；否则命中测试与穿透都按一个看不见的矩形算，
        // 猫第一次走动时窗口会突然跳走。
        if self.world.pos != before {
            self.relayout()?;
        }
        let now = self.clock.unix();
        let elapsed = now.0.saturating_sub(saved.saved_at);
        self.feed(vec![Event::CatchUp {
            elapsed_ms: elapsed,
        }])?;
        // 平台给的开机时刻是 now 减开机以来的滴答数，Windows 的滴答数连睡眠时间一起算，
        // 所以睡醒不会误判成重启。两次启动之间系统时间被往前调了才会误判，代价只是多一句早上好。
        let rebooted = self
            .platform
            .boot_time()
            .map(|boot| boot.0 > saved.saved_at)
            .unwrap_or(false);
        if rebooted {
            self.feed(vec![Event::Lifecycle {
                what: Lifecycle::Boot,
                now,
            }])?;
        }
        // 版本对不上不拦，多半是换了新旧版本：旧程序读新文件会少认几个字段，留一句日志方便查“猫怎么忘了”。
        let version_note = if saved.version != crate::profile::VERSION {
            format!(
                "，档案版本 {}，当前 {}",
                saved.version,
                crate::profile::VERSION
            )
        } else {
            String::new()
        };
        self.logger.info(
            "run",
            &format!(
                "载入档案：离线 {} 分钟{}{version_note}",
                elapsed / 60_000,
                if rebooted { "，电脑重启过" } else { "" }
            ),
        );
        Ok(())
    }

    /// 把数值、位置与心思进度写进档案。
    pub(in crate::runtime) fn save_profile(&mut self) {
        self.last_save = self.clock.mono();
        let mut profile =
            crate::profile::Profile::from_snapshot(&self.world.snapshot(), self.clock.unix());
        // 记忆跟着档案走，没配大模型时也存在。
        profile.memory = match self.brain.as_ref() {
            Some(brain) => brain.memory.notes.clone(),
            None => self.memory_without_brain.notes.clone(),
        };
        if let Err(e) = crate::profile::save(&self.profile_path, &profile) {
            self.logger.warn("run", &format!("档案没写进去：{e}"));
        }
    }

    /// 重新读提醒表。命令行改完提醒后通过控制通道叫实例调它。
    pub(in crate::runtime) fn reload_reminders(&mut self) -> io::Result<()> {
        let entries = crate::reminders::load(&self.reminders_path)?;
        let list: Vec<_> = entries.iter().map(|e| e.to_reminder()).collect();
        self.sync_reminders_summary(&entries);
        self.logger
            .info("run", &format!("载入 {} 条手动提醒", list.len()));
        self.feed(vec![Event::Reminders(list)])
    }
}

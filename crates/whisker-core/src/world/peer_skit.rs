//! 多猫同屏轻量小剧场纯内核引擎（ID-61）：支持同步慢眨眼示好、轮流拨毛线球与互相蹭颊贴贴，带 260px 近距阈值、45s 防刷屏冷却、单猫玩法互斥与全量隐私门控。

use crate::{affect::AffectChannel, behavior::MicroId, event::PeerSkitKind};

use super::*;

/// 多猫同屏小剧场触发的最大逻辑距离阈值（逻辑像素）。
pub const PEER_SKIT_MAX_DIST_PX: f32 = 260.0;
/// 多猫同屏小剧场全局冷却时长（毫秒），防刷屏。
pub const PEER_SKIT_COOLDOWN_MS: u64 = 45_000;
/// 单次多猫同屏小剧场演出持续时长（毫秒）。
pub const PEER_SKIT_DURATION_MS: u64 = 2_800;
/// 近距空闲多久后自动触发一次轻量同屏小剧场（毫秒）。
pub const PEER_SKIT_AUTO_IDLE_MS: u64 = 6_000;

/// 供控制面与测试读取的只读多猫小剧场状态快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSkitStatus {
    pub active: bool,
    pub kind: Option<PeerSkitKind>,
    pub peer_id: Option<String>,
    pub remaining_ms: u64,
    pub completed_count: u32,
}

impl PeerSkitStatus {
    /// 当前小剧场的稳定协议字符串标签（`none|blink|yarn|nuzzle`）。
    pub const fn kind_label(&self) -> &'static str {
        match self.kind {
            None => "none",
            Some(kind) => kind.as_str(),
        }
    }
}

/// `World` 内部持有的多猫同屏小剧场状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct PeerSkitState {
    active: Option<PeerSkitKind>,
    peer_id: Option<String>,
    elapsed_ms: u64,
    last_skit_at: Option<MonoMs>,
    near_idle_ms: u64,
    completed_count: u32,
    seq: u64,
}

impl PeerSkitState {
    pub(super) fn new() -> Self {
        Self {
            active: None,
            peer_id: None,
            elapsed_ms: 0,
            last_skit_at: None,
            near_idle_ms: 0,
            completed_count: 0,
            seq: 0,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

impl World {
    /// 当前是否命中多猫同屏小剧场的隐私、安全或单猫玩法互斥门控。
    pub(super) fn peer_skit_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.do_not_disturb
            || self.pomodoro.is_quiet_focus()
            || self.behavior.is_held()
            || self.behavior.is_physical()
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
            || self.yarn_active()
            || self.scratch_break_active()
            || self.nest_occupied()
    }

    /// 当前是否正处于多猫同屏小剧场演出中。
    pub fn peer_skit_active(&self) -> bool {
        self.peer_skit.is_active() && !self.peer_skit_blocked()
    }

    /// 导出只读多猫小剧场状态快照；命中隐私或安全门控时即时返回静默态。
    pub fn peer_skit_status(&self) -> PeerSkitStatus {
        if self.peer_skit_blocked() || self.peer_skit.active.is_none() {
            return PeerSkitStatus {
                active: false,
                kind: None,
                peer_id: None,
                remaining_ms: 0,
                completed_count: self.peer_skit.completed_count,
            };
        }
        PeerSkitStatus {
            active: true,
            kind: self.peer_skit.active,
            peer_id: self.peer_skit.peer_id.clone(),
            remaining_ms: PEER_SKIT_DURATION_MS.saturating_sub(self.peer_skit.elapsed_ms),
            completed_count: self.peer_skit.completed_count,
        }
    }

    /// 安全退出当前多猫小剧场。
    pub(super) fn exit_peer_skit_safely(&mut self) {
        self.peer_skit.active = None;
        self.peer_skit.peer_id = None;
        self.peer_skit.elapsed_ms = 0;
        self.peer_skit.near_idle_ms = 0;
    }

    fn nearest_skit_peer(&self) -> Option<(String, Point)> {
        let scale = safe_scale(self.scale);
        let cx = i64::from(self.pos.x) + i64::from(self.size.x / 2);
        let cy = i64::from(self.pos.y) + i64::from(self.size.y / 2);
        let mut best: Option<(f32, String, Point)> = None;
        for peer in &self.peers {
            if peer.sleeping {
                continue;
            }
            let dx = (i64::from(peer.head.x) - cx) as f32 / scale;
            let dy = (i64::from(peer.head.y) - cy) as f32 / scale;
            let dist = dx.hypot(dy);
            if dist.is_finite()
                && dist <= PEER_SKIT_MAX_DIST_PX
                && best.as_ref().is_none_or(|(b, _, _)| dist < *b)
            {
                best = Some((dist, peer.id.clone(), peer.head));
            }
        }
        best.map(|(_, id, head)| (id, head))
    }

    fn skit_cooldown_ready(&self, now: MonoMs) -> bool {
        self.peer_skit
            .last_skit_at
            .is_none_or(|t| now.0.saturating_sub(t.0) >= PEER_SKIT_COOLDOWN_MS)
    }

    /// 处理显式 `Event::PeerSkit(PeerSkitKind)` 触发。
    pub(super) fn handle_peer_skit(&mut self, kind: PeerSkitKind) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        self.start_peer_skit(kind, now)
    }

    fn start_peer_skit(&mut self, kind: PeerSkitKind, now: MonoMs) -> Vec<Effect> {
        if self.peer_skit_blocked()
            || self.behavior.current == Behavior::Sleep
            || !self.skit_cooldown_ready(now)
        {
            return Vec::new();
        }
        let Some((peer_id, peer_head)) = self.nearest_skit_peer() else {
            return Vec::new();
        };
        if self.sunbath_active() {
            self.exit_env_act_safely();
        }

        let cx = self.pos.x.saturating_add(self.size.x / 2);
        if peer_head.x != cx {
            self.behavior.facing_left = peer_head.x < cx;
        }

        self.peer_skit.active = Some(kind);
        self.peer_skit.peer_id = Some(peer_id);
        self.peer_skit.elapsed_ms = 0;
        self.peer_skit.last_skit_at = Some(now);
        self.peer_skit.near_idle_ms = 0;
        self.peer_skit.completed_count = self.peer_skit.completed_count.saturating_add(1);
        self.current_rig = None;

        let mut effects = Vec::new();
        match kind {
            PeerSkitKind::SyncSlowBlink => {
                let _ = self.behavior.force_micro(MicroId::SlowBlink, None);
                self.affect.apply_impulse(AffectChannel::Joy, 0.14);
            }
            PeerSkitKind::ShareYarn => {
                self.affect.apply_impulse(AffectChannel::Joy, 0.18);
                self.rig_blender.apply_impulse(0.0, -40.0, 5.0);
                if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.58, now) {
                    effects.push(snd);
                }
                if !self.perception.is_quiet() {
                    effects.push(Effect::Speak {
                        text: "一起拨毛线球呀！".to_string(),
                        ms: 2_400,
                        reason: Reason::Petted {
                            action: Action::Play,
                        },
                    });
                }
            }
            PeerSkitKind::CheekNuzzle => {
                let _ = self.behavior.force_micro(MicroId::CheekRub, None);
                self.affect.apply_impulse(AffectChannel::Joy, 0.22);
                if let Some(snd) = self.try_emit_sound(SoundCue::Purr, 0.62, now) {
                    effects.push(snd);
                }
            }
        }
        effects.push(Effect::Present);
        effects
    }

    /// 每拍推进多猫同屏小剧场计时收尾与近距空闲低频自动触发。
    pub(super) fn tick_peer_skit(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if self.peer_skit_blocked() {
            if self.peer_skit.is_active() {
                self.exit_peer_skit_safely();
            }
            self.peer_skit.near_idle_ms = 0;
            return Vec::new();
        }

        if self.peer_skit.active.is_some() {
            self.peer_skit.elapsed_ms = self.peer_skit.elapsed_ms.saturating_add(dt_ms);
            if self.peer_skit.elapsed_ms >= PEER_SKIT_DURATION_MS {
                self.exit_peer_skit_safely();
            }
            return Vec::new();
        }

        if matches!(
            self.behavior.current,
            Behavior::Idle | Behavior::Watch | Behavior::Greet | Behavior::Nuzzle
        ) && self.skit_cooldown_ready(now)
            && self.nearest_skit_peer().is_some()
        {
            self.peer_skit.near_idle_ms = self.peer_skit.near_idle_ms.saturating_add(dt_ms);
            if self.peer_skit.near_idle_ms >= PEER_SKIT_AUTO_IDLE_MS {
                self.peer_skit.seq = self.peer_skit.seq.wrapping_add(1);
                let mut x = self.seed ^ self.peer_skit.seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let kind = match crate::xorshift64(&mut x) % 3 {
                    0 => PeerSkitKind::SyncSlowBlink,
                    1 => PeerSkitKind::ShareYarn,
                    _ => PeerSkitKind::CheekNuzzle,
                };
                return self.start_peer_skit(kind, now);
            }
        } else {
            self.peer_skit.near_idle_ms = 0;
        }
        Vec::new()
    }
}

//! 行为状态机的状态进入、时间推进与同伴查找。

use super::*;

impl BehaviorState {
    pub(super) fn enter(&mut self, next: Behavior, now: MonoMs, ctx: &Context) {
        self.started = now;
        self.current = next;
        if next != Behavior::Idle {
            self.wander_idle_ms = 0;
        }
        if !matches!(next, Behavior::Greet | Behavior::Chase | Behavior::Nuzzle) {
            self.clear_peer();
        }
        match next {
            Behavior::Sleep => {
                self.until = MonoMs(now.0.saturating_add(SLEEP_MIN_MS));
                self.sleep_budget_ms = SLEEP_MAX_MS / 2 + self.next_rand() % (SLEEP_MAX_MS / 2);
                self.awake_ms = 0;
                // 睡在哪，哪就是窝。换了屏之后窝被夹到这块屏上，下次回的还是这里。
                self.nest = Point::new(ctx.window.x, ctx.window.y);
                // 下一次醒多久又回去，重新掷一次。
                self.awake_budget_ms =
                    AWAKE_BUDGET_MS / 2 + self.next_rand() % (AWAKE_BUDGET_MS / 2);
                self.interest = 0.0;
                self.near_cursor_ms = 0;
                self.walking_to_nest = false;
            }
            Behavior::Chase => {
                self.until = MonoMs(now.0.saturating_add(CHASE_PATIENCE_MS));
                self.phase = 0.0;
            }
            Behavior::Pounce => {
                self.until = MonoMs(now.0.saturating_add(POUNCE_MS));
                // 扑过了这一轮就结束，想再追得重新看上它。不然扑完发呆一拍又追，停不下来。
                self.interest = 0.0;
                self.near_cursor_ms = 0;
            }
            Behavior::Watch => self.until = MonoMs(now.0.saturating_add(WATCH_MAX_MS)),
            Behavior::Type => {
                self.until = MonoMs(now.0.saturating_add(TYPE_MS));
                self.type_cooldown_until = MonoMs(now.0.saturating_add(TYPE_COOLDOWN_MS));
                self.phase = 0.0;
            }
            Behavior::Stretch => self.until = MonoMs(now.0.saturating_add(STRETCH_MS)),
            Behavior::Greet => {
                self.until = MonoMs(now.0.saturating_add(PEER_GREET_MS));
                self.phase = 0.0;
            }
            Behavior::Nuzzle => {
                self.until = MonoMs(now.0.saturating_add(PEER_NUZZLE_MS));
                self.phase = 0.0;
            }
            Behavior::Idle => {
                self.until = MonoMs(
                    now.0
                        .saturating_add(IDLE_MIN_MS + self.next_rand() % IDLE_MAX_EXTRA_MS),
                );
                self.walk_to = None;
                self.wander_idle_ms = 0;
                self.wander_target_ms = self.roll_wander_target();
            }
            Behavior::Walk => {
                let here = Point::new(ctx.window.x, ctx.window.y);
                let to = self.walk_to.unwrap_or(here);
                let dx = (i64::from(to.x) - i64::from(here.x)).abs();
                let dy = (i64::from(to.y) - i64::from(here.y)).abs();
                let dist = (dx + dy) as f64;
                let speed = f64::from(WALK_SPEED) * f64::from(safe_scale(ctx.scale));
                let ms = (dist / speed * 1000.0).clamp(0.0, u64::MAX as f64) as u64;
                self.until = MonoMs(now.0.saturating_add(ms).saturating_add(3000));
                self.phase = 0.0;
            }
        }
    }

    /// 推进动作，返回窗口的新位置。
    pub(super) fn advance(&mut self, now: MonoMs, dt: f32, ctx: &Context) -> Option<Point> {
        let here = Point::new(ctx.window.x, ctx.window.y);
        let scale = safe_scale(ctx.scale);
        match self.current {
            Behavior::Walk => {
                let to = self.walk_to?;
                // 纯竖直的一步没有左右可言，保持原来的朝向。横坐标相同还硬比大小，会把它翻成朝右。
                if to.x != here.x {
                    self.facing_left = to.x < here.x;
                }
                self.phase += dt * 9.0;
                let (new, _) = step_toward(here, to, WALK_SPEED * scale * dt);
                Some(new)
            }
            Behavior::Chase => {
                if self.peer_target.is_some() {
                    let peer = self.find_peer(ctx)?.clone();
                    self.peer_head = Some(peer.head);
                    let offset = (PEER_STOP_OFFSET * scale).round() as i32;
                    let side_x = if here.x <= peer.pos.x {
                        peer.pos.x.saturating_sub(offset)
                    } else {
                        peer.pos.x.saturating_add(offset)
                    };
                    let target = clamp_point(
                        Point::new(side_x, floor_y(&ctx.work, &ctx.window)),
                        &ctx.work,
                        &ctx.window,
                    );
                    if target.x != here.x {
                        self.facing_left = target.x < here.x;
                    }
                    self.phase += dt * 16.0;
                    let (new, arrived) = step_toward(here, target, CHASE_SPEED * 0.85 * scale * dt);
                    if within_nuzzle_range(new, &peer, scale) {
                        let new_center_x = new.x.saturating_add(ctx.window.w / 2);
                        self.facing_left = peer.head.x < new_center_x;
                        self.enter(Behavior::Nuzzle, now, ctx);
                        return Some(new);
                    }
                    if arrived {
                        // 已经贴到工作区边缘仍够不到同伴（例如对方在另一块屏或被拖到高处），结束追逐。
                        self.clear_peer();
                        self.peer_cooldown_until = MonoMs(now.0.saturating_add(PEER_COOLDOWN_MS));
                        self.enter(Behavior::Idle, now, ctx);
                        return Some(new);
                    }
                    return Some(new);
                }
                let cursor = ctx.perception.cursor?;
                // 让头落在鼠标上，窗口左上角要往回退头的偏移。
                let target = Point::new(
                    cursor.x.saturating_sub((HEAD_CENTER.0 * scale) as i32),
                    floor_y(&ctx.work, &ctx.window),
                );
                if target.x != here.x {
                    self.facing_left = target.x < here.x;
                }
                self.phase += dt * 18.0;
                let (new, _) = step_toward(here, target, CHASE_SPEED * scale * dt);
                if (i64::from(target.x) - i64::from(here.x)).abs() as f32 <= POUNCE_RANGE * scale {
                    self.enter(Behavior::Pounce, now, ctx);
                    None
                } else {
                    Some(new)
                }
            }
            _ => None,
        }
    }

    pub(super) fn find_peer<'a>(&self, ctx: &Context<'a>) -> Option<&'a PeerCat> {
        let id = self.peer_target.as_deref()?;
        ctx.peers.iter().find(|peer| peer.id == id)
    }
}

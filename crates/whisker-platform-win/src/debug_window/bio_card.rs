//! 调试窗口底部通栏卡片（Card 12）：Wave 3 T6 生理共振四分区遥测、状态直写、时间快进、成长倍率覆盖与审计流。

use whisker_platform::{
    bio_debug::{
        BioDebugAction, BioDebugSnapshot, BioStateWrite, BioTimeStep, GrowthPacePreset,
        MAX_RECENT_BIO_LOGS,
    },
    debug::DebugAction,
};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, ES_AUTOHSCROLL, WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::{
    ui::{
        ChildSpec, SurfaceRole, UiFonts, spawn_child,
        widgets::{self, WidgetKind},
    },
    window_text,
};

use super::{
    CtrlSet, DEBUG_WIN,
    layout::{scroll_edit_to_end, set_text_if_changed},
    paint::{BIO_CARD_Y, BIO_INNER_W, BIO_INNER_X, LRect, TOP_COL_W, TOP_RIGHT_X},
    push_action,
};

const SS_NOPREFIX_VAL: u32 = 0x0080;
const SS_CENTERIMAGE_VAL: u32 = 0x0200;
const ES_RIGHT_VAL: u32 = 0x0002;
const ES_MULTILINE_VAL: u32 = 0x0004;
const ES_AUTOVSCROLL_VAL: u32 = 0x0040;
const ES_READONLY_VAL: u32 = 0x0800;

/// T6 状态直写区紧凑输入框数量（体脂、胃充盈、犯腻、能量结余、社交电量、信任）。
pub(super) const NUM_BIO_EDITS: usize = 6;
pub(super) const ID_BIO_BANNER: i32 = 4600;
pub(super) const ID_BIO_EDIT_BASE: i32 = 4610;
pub(super) const ID_BIO_APPLY_STATE: i32 = 4620;
pub(super) const ID_BIO_TIME_BASE: i32 = 4630;
pub(super) const ID_BIO_PACE_BASE: i32 = 4640;
pub(super) const ID_BIO_RESET_TUNING: i32 = 4648;
pub(super) const ID_BIO_AUDIT_EDIT: i32 = 4650;

const BIO_EDIT_LABELS: [&str; NUM_BIO_EDITS] = ["体脂", "胃充盈", "犯腻", "结余", "电量", "信任"];
const BIO_STATE_ROW_Y: i32 = BIO_CARD_Y + 206;
const BIO_TIME_ROW_Y: i32 = BIO_CARD_Y + 246;
const BIO_PACE_ROW_Y: i32 = BIO_CARD_Y + 278;

/// 状态直写「写入生理状态」按钮逻辑矩形。
pub(super) const BIO_APPLY_BTN_RECT: LRect =
    LRect::new(BIO_INNER_X + 722, BIO_STATE_ROW_Y - 1, 140, 24);
/// 成长倍率「一键恢复默认」按钮逻辑矩形。
pub(super) const BIO_RESET_BTN_RECT: LRect = LRect::new(BIO_INNER_X + 678, BIO_PACE_ROW_Y, 184, 26);
/// `target = "bio"` 审计流只读多行输入框逻辑外框。
pub(super) const BIO_AUDIT_RECT: LRect =
    LRect::new(BIO_INNER_X, BIO_CARD_Y + 340, BIO_INNER_W, 102);

/// 返回第 `i` 个生理状态直写输入框的逻辑外框。
pub(super) const fn bio_state_edit_rect(i: usize) -> LRect {
    let slot_x = BIO_INNER_X + (i as i32) * 120;
    LRect::new(slot_x + 48, BIO_STATE_ROW_Y, 62, 22)
}

/// 返回第 `i` 个时间快进按钮（`+1h` / `+8h 过夜` / `+24h` / `+3d 离线`）的逻辑矩形。
pub(super) const fn bio_time_btn_rect(i: usize) -> LRect {
    LRect::new(BIO_INNER_X + 78 + (i as i32) * 198, BIO_TIME_ROW_Y, 190, 26)
}

/// 返回第 `i` 个成长倍率按钮（`1.0×` / `2.5×` / `5.0×` / `20.0×`）的逻辑矩形。
pub(super) const fn bio_pace_btn_rect(i: usize) -> LRect {
    LRect::new(BIO_INNER_X + 78 + (i as i32) * 148, BIO_PACE_ROW_Y, 140, 26)
}

/// 返回 T6 卡片内指定输入框控件 ID 的逻辑外框，供焦点环与背景描边复用。
pub(super) fn bio_edit_rect(id: i32) -> Option<LRect> {
    if (ID_BIO_EDIT_BASE..ID_BIO_EDIT_BASE + NUM_BIO_EDITS as i32).contains(&id) {
        Some(bio_state_edit_rect((id - ID_BIO_EDIT_BASE) as usize))
    } else if id == ID_BIO_AUDIT_EDIT {
        Some(BIO_AUDIT_RECT)
    } else {
        None
    }
}

/// 返回 T6 卡片内所有需要绘制圆角输入底框的逻辑矩形（6 个状态框 + 1 个审计流只读框）。
pub(super) const fn bio_all_input_rects() -> [LRect; NUM_BIO_EDITS + 1] {
    [
        bio_state_edit_rect(0),
        bio_state_edit_rect(1),
        bio_state_edit_rect(2),
        bio_state_edit_rect(3),
        bio_state_edit_rect(4),
        bio_state_edit_rect(5),
        BIO_AUDIT_RECT,
    ]
}

#[derive(Clone, Copy)]
struct BioCtx {
    parent: HWND,
    inst: HINSTANCE,
    dpi: i32,
}

impl BioCtx {
    unsafe fn ctrl(
        self,
        font: HFONT,
        class: &str,
        text: &str,
        style: u32,
        r: LRect,
        id: i32,
    ) -> HWND {
        let spec = ChildSpec {
            class,
            text,
            style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            id,
        };
        unsafe { spawn_child(self.parent, self.inst, font, self.dpi, &spec) }
    }

    unsafe fn btn(self, font: HFONT, text: &str, r: LRect, id: i32, kind: ButtonKind) {
        let style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let h = unsafe { self.ctrl(font, "BUTTON", text, style, r, id) };
        let widget = WidgetKind::Push {
            kind,
            bg: SurfaceRole::Card,
        };
        unsafe { widgets::attach_widget(h, widget, false) };
    }
}

/// 在滚动视口底部构建 Card 12「生理共振（T6 · 仅内存）」全部控件并回填句柄。
pub(super) unsafe fn build_bio_card(
    pane: HWND,
    inst: HINSTANCE,
    fonts: &UiFonts,
    dpi: i32,
    ctrls: &mut CtrlSet,
) {
    let ctx = BioCtx {
        parent: pane,
        inst,
        dpi,
    };
    let body = fonts.caption;
    let bold = fonts.section;
    let single_lbl = SS_NOPREFIX_VAL | SS_CENTERIMAGE_VAL;
    unsafe {
        let _ = ctx.ctrl(
            bold,
            "STATIC",
            "生理共振（T6 · 仅内存）",
            single_lbl,
            LRect::new(BIO_INNER_X, BIO_CARD_Y + 10, 320, 18),
            0,
        );
        ctrls.bio_banner = ctx.ctrl(
            bold,
            "STATIC",
            "BioTuning：默认参数（5.0× · 覆盖仅驻留内存，不落盘）",
            single_lbl,
            LRect::new(BIO_INNER_X + 328, BIO_CARD_Y + 10, BIO_INNER_W - 328, 18),
            ID_BIO_BANNER,
        );

        let _ = ctx.ctrl(
            bold,
            "STATIC",
            "实时生理遥测（只读）",
            single_lbl,
            LRect::new(BIO_INNER_X, BIO_CARD_Y + 34, TOP_COL_W, 18),
            0,
        );
        ctrls.bio_telemetry_lbl = ctx.ctrl(
            body,
            "STATIC",
            "",
            SS_NOPREFIX_VAL,
            LRect::new(BIO_INNER_X, BIO_CARD_Y + 54, TOP_COL_W, 114),
            0,
        );

        let _ = ctx.ctrl(
            bold,
            "STATIC",
            "计算型指南（实时速算）",
            single_lbl,
            LRect::new(TOP_RIGHT_X, BIO_CARD_Y + 34, TOP_COL_W, 18),
            0,
        );
        ctrls.bio_guide_lbl = ctx.ctrl(
            body,
            "STATIC",
            "",
            SS_NOPREFIX_VAL,
            LRect::new(TOP_RIGHT_X, BIO_CARD_Y + 54, TOP_COL_W, 114),
            0,
        );

        let _ = ctx.ctrl(
            bold,
            "STATIC",
            "生理状态直写（体脂/信任 0..100 · 胃充盈/犯腻/电量 0..1 · 结余 -300..300；肌肉与情绪沿用当前值）",
            single_lbl,
            LRect::new(BIO_INNER_X, BIO_CARD_Y + 182, BIO_INNER_W, 18),
            0,
        );
        let edit_style = WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_RIGHT_VAL;
        for (i, label) in BIO_EDIT_LABELS.iter().enumerate() {
            let slot_x = BIO_INNER_X + (i as i32) * 120;
            let _ = ctx.ctrl(
                body,
                "STATIC",
                label,
                single_lbl,
                LRect::new(slot_x, BIO_STATE_ROW_Y + 1, 46, 20),
                0,
            );
            let frame = bio_state_edit_rect(i);
            ctrls.bio_edits[i] = ctx.ctrl(
                body,
                "EDIT",
                "",
                edit_style,
                frame.edit_inner(),
                ID_BIO_EDIT_BASE + i as i32,
            );
        }
        ctx.btn(
            bold,
            "写入生理状态",
            BIO_APPLY_BTN_RECT,
            ID_BIO_APPLY_STATE,
            ButtonKind::Primary,
        );

        let _ = ctx.ctrl(
            body,
            "STATIC",
            "时间快进",
            single_lbl,
            LRect::new(BIO_INNER_X, BIO_TIME_ROW_Y + 3, 72, 20),
            0,
        );
        for (i, step) in BioTimeStep::ALL.iter().enumerate() {
            ctx.btn(
                body,
                step.label(),
                bio_time_btn_rect(i),
                ID_BIO_TIME_BASE + i as i32,
                ButtonKind::Secondary,
            );
        }

        let _ = ctx.ctrl(
            body,
            "STATIC",
            "成长倍率",
            single_lbl,
            LRect::new(BIO_INNER_X, BIO_PACE_ROW_Y + 3, 72, 20),
            0,
        );
        for (i, preset) in GrowthPacePreset::ALL.iter().enumerate() {
            ctx.btn(
                body,
                preset.label(),
                bio_pace_btn_rect(i),
                ID_BIO_PACE_BASE + i as i32,
                ButtonKind::Secondary,
            );
        }
        ctx.btn(
            body,
            "一键恢复默认",
            BIO_RESET_BTN_RECT,
            ID_BIO_RESET_TUNING,
            ButtonKind::Secondary,
        );

        let _ = ctx.ctrl(
            bold,
            "STATIC",
            &format!("最近 target=\"bio\" 审计流（最多 {MAX_RECENT_BIO_LOGS} 条）"),
            single_lbl,
            LRect::new(BIO_INNER_X, BIO_CARD_Y + 318, BIO_INNER_W, 18),
            0,
        );
        let audit_style = WS_VSCROLL.0 | ES_MULTILINE_VAL | ES_AUTOVSCROLL_VAL | ES_READONLY_VAL;
        ctrls.bio_audit_edit = ctx.ctrl(
            body,
            "EDIT",
            "",
            audit_style,
            BIO_AUDIT_RECT.edit_inner(),
            ID_BIO_AUDIT_EDIT,
        );
    }
}

/// 同步 T6 生理共振卡片的只读遥测、计算型指南、受脏位保护的状态输入框与审计流。
pub(super) unsafe fn sync_bio_card(
    c: &CtrlSet,
    bio: &BioDebugSnapshot,
    bio_dirty: &[bool; NUM_BIO_EDITS],
    focused: HWND,
) {
    let overridden = bio.override_banner.is_some() || bio.tuning.is_overridden();
    let banner = if overridden {
        "[警示] BioTuning 参数已临时覆盖（仅内存生效，未落盘）"
    } else {
        "BioTuning：默认参数（5.0× · 覆盖仅驻留内存，不落盘）"
    };
    let state_texts: [String; NUM_BIO_EDITS] = [
        format!("{:.1}", bio.state.body_fat),
        format!("{:.2}", bio.state.stomach_fullness),
        format!("{:.2}", bio.state.treat_satiation),
        format!("{:.1}", bio.state.energy_balance),
        format!("{:.2}", bio.state.social_battery),
        format!("{:.1}", bio.state.trust),
    ];
    let audit_text = format_bio_audit_logs(bio);
    unsafe {
        set_text_if_changed(c.bio_banner, banner);
        set_text_if_changed(c.bio_telemetry_lbl, &format_bio_telemetry(bio));
        set_text_if_changed(c.bio_guide_lbl, &format_bio_guide(bio));
        for i in 0..NUM_BIO_EDITS {
            let h = c.bio_edits[i];
            if focused != h && !bio_dirty[i] {
                set_text_if_changed(h, &state_texts[i]);
            }
        }
        let audit_changed =
            !c.bio_audit_edit.is_invalid() && window_text(c.bio_audit_edit) != audit_text;
        if audit_changed {
            set_text_if_changed(c.bio_audit_edit, &audit_text);
            if focused != c.bio_audit_edit {
                scroll_edit_to_end(c.bio_audit_edit);
            }
        }
    }
}

/// 处理 T6 生理共振卡片的按钮点击；命中并处理时返回 `true`。
pub(super) unsafe fn handle_click(id: i32) -> bool {
    if id == ID_BIO_APPLY_STATE {
        unsafe { submit_bio_state() };
        return true;
    }
    if (ID_BIO_TIME_BASE..ID_BIO_TIME_BASE + BioTimeStep::ALL.len() as i32).contains(&id) {
        let step = BioTimeStep::ALL[(id - ID_BIO_TIME_BASE) as usize];
        push_action(DebugAction::Bio(BioDebugAction::FastForward(step)));
        return true;
    }
    if (ID_BIO_PACE_BASE..ID_BIO_PACE_BASE + GrowthPacePreset::ALL.len() as i32).contains(&id) {
        let preset = GrowthPacePreset::ALL[(id - ID_BIO_PACE_BASE) as usize];
        push_action(DebugAction::Bio(BioDebugAction::SetGrowthPacePreset(
            preset,
        )));
        return true;
    }
    if id == ID_BIO_RESET_TUNING {
        push_action(DebugAction::Bio(BioDebugAction::ResetTuning));
        return true;
    }
    false
}

unsafe fn submit_bio_state() {
    let ctx = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            let base = w.snapshot.as_ref().map(|s| s.bio.state).unwrap_or_default();
            Some((w.ctrls, base))
        })
        .ok()
        .flatten();
    let Some((ctrls, base)) = ctx else {
        return;
    };
    let mut vals = [0.0f32; NUM_BIO_EDITS];
    let mut bad: Vec<&'static str> = Vec::new();
    for (i, &edit) in ctrls.bio_edits.iter().enumerate() {
        let raw = unsafe { window_text(edit) };
        match raw.trim().parse::<f32>() {
            Ok(v) if v.is_finite() => vals[i] = v,
            _ => bad.push(BIO_EDIT_LABELS[i]),
        }
    }
    if !bad.is_empty() {
        unsafe {
            set_text_if_changed(
                ctrls.feedback,
                &format!("生理状态格式错误：{}", bad.join("、")),
            );
        }
        return;
    }
    let write = BioStateWrite {
        body_fat: vals[0],
        muscle: base.muscle,
        stomach_fullness: vals[1],
        treat_satiation: vals[2],
        energy_balance: vals[3],
        social_battery: vals[4],
        trust: vals[5],
        affect: base.affect,
    }
    .sanitized();
    let _ = DEBUG_WIN.try_with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut()
            && let Some(w) = g.as_mut()
        {
            w.bio_dirty = [false; NUM_BIO_EDITS];
        }
    });
    push_action(DebugAction::Bio(BioDebugAction::ApplyState(write)));
}

fn format_bio_telemetry(bio: &BioDebugSnapshot) -> String {
    let st = &bio.state;
    let tel = &bio.telemetry;
    let h = &tel.habits;
    let overstim = if tel.overstimulated {
        "过刺激迟滞"
    } else {
        "正常"
    };
    let belly = if tel.belly_unlocked {
        "已解锁"
    } else {
        "未解锁"
    };
    format!(
        "体态：体脂 {:.1}  肌肉 {:.1}  成长倍率 {:.1}×\r\n\
         代谢：BMR {:.1} kcal/h  结余 {:+.1}  活跃 {:.1} kcal\r\n\
         胃部：充盈 {:.0}%  零食犯腻 {:.0}%\r\n\
         社交：电量 {:.0}%（{overstim}）  信任 {:.1}（露肚皮：{belly}）\r\n\
         L4 派生：软硬 {:.1}  依赖 {:.1}  活力 {:.1}\r\n\
         玩法亲和：球{:.2} 箱{:.2} 晒{:.2} 窝{:.2} 抓{:.2}\r\n\
         昼夜偏移：{:+.2} h  瞬时情绪：喜{:.2}/惧{:.2}/怒{:.2}",
        st.body_fat,
        st.muscle,
        bio.tuning.growth_pace,
        tel.bmr_per_hour,
        tel.energy_balance,
        tel.daily_active_kcal,
        st.stomach_fullness * 100.0,
        st.treat_satiation * 100.0,
        st.social_battery * 100.0,
        st.trust,
        tel.effective_softness,
        tel.effective_dependency,
        tel.effective_lively,
        h.yarn_ball,
        h.peek_box,
        h.sunbath,
        h.cozy_nest,
        h.scratch_break,
        tel.owner_peak_hour_offset,
        st.affect[0],
        st.affect[1],
        st.affect[2],
    )
}

fn format_bio_guide(bio: &BioDebugSnapshot) -> String {
    let mut lines: Vec<String> = bio
        .guide
        .summary_lines()
        .into_iter()
        .map(|l| format!("• {l}"))
        .collect();
    let t = &bio.tuning;
    lines.push(format!(
        "• 生效汇率：囤脂 {:.1} / 燃脂 {:.1} kcal  死区 ±{:.0}  信任日上限 {:.1}",
        t.effective_fat_gain_kcal_per_unit(),
        t.effective_fat_burn_kcal_per_unit(),
        t.energy_deadzone_kcal,
        t.effective_trust_daily_cap(),
    ));
    lines.join("\r\n")
}

fn format_bio_audit_logs(bio: &BioDebugSnapshot) -> String {
    if bio.telemetry.recent_bio_logs.is_empty() {
        return "暂无 target=\"bio\" 审计日志。".to_string();
    }
    bio.telemetry
        .recent_bio_logs
        .iter()
        .map(|e| format!("[{}] {}", e.level.as_str(), e.format_line()))
        .collect::<Vec<_>>()
        .join("\r\n")
}

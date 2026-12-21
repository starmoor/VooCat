//! 开箱输入浮窗的 GDI 资源封装、真圆角裁切、锚点定位与 Win32 窗口创建。

use whisker_core::geom::Point;
use whisker_render::ui::{
    colorref,
    controls::{CALL_INPUT_DARK, CALL_INPUT_LIGHT},
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_PITCH,
    DeleteObject, FF_DONTCARE, HBRUSH, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, LWA_COLORKEY, SetLayeredWindowAttributes,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        UiBrushes, UiFonts, clamp_to_work, dpi_for_point, fonts, init_common_controls,
        outer_size_for_client, scale_dpi, theme, work_area_for_point,
    },
};

use super::{
    ActiveKind, CLASS_NAME, NAMEPLATE_COLOR_KEY, OnboardWindow, WIN_STYLE,
    call_layout::CALL_CORNER_RADIUS, client_size, controls::build_children, handlers::wnd_proc,
    win_ex_style,
};

pub(super) struct ColorKeyBrush(pub(super) HBRUSH);

impl ColorKeyBrush {
    pub(super) fn new() -> Self {
        // SAFETY: 创建独占纯色画刷用于第三幕透明抠像底色，析构时释放。
        Self(unsafe { CreateSolidBrush(COLORREF(NAMEPLATE_COLOR_KEY)) })
    }
}

impl Drop for ColorKeyBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归本结构体独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// 第四幕输入框专属纯色画刷，与 `render_frosted_call_bg` 的圆角输入框内部填色字节级一致。
pub(super) struct CallInputBrush(pub(super) HBRUSH);

impl CallInputBrush {
    pub(super) fn current_rgba() -> [u8; 4] {
        if theme::is_dark() {
            CALL_INPUT_DARK
        } else {
            CALL_INPUT_LIGHT
        }
    }

    pub(super) fn new() -> Self {
        // SAFETY: 创建独占纯色画刷用于第四幕输入框 `WM_CTLCOLOREDIT`，析构时释放。
        Self(unsafe { CreateSolidBrush(COLORREF(colorref(Self::current_rgba()))) })
    }
}

impl Drop for CallInputBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归本结构体独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// 第四幕现代悬浮卡微标题专用 15px Semibold 字体，随结构体释放自动销毁。
pub(super) struct TitleFont(pub(super) HFONT);

impl TitleFont {
    pub(super) fn new(dpi: i32) -> Self {
        let face = fonts::active_face();
        // SAFETY: 句柄由本结构体独占管理。
        let h = unsafe {
            crate::create_font(
                &face,
                -scale_dpi(15, dpi),
                600,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            )
        };
        Self(h)
    }
}

impl Drop for TitleFont {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归本结构体独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// 为第四幕窗口施加真圆角区域裁切，确保 Windows 10/11 下四角干净圆润不露硬直角。
pub(super) unsafe fn apply_call_round_region(hwnd: HWND, ow: i32, oh: i32, dpi: i32) {
    if hwnd.is_invalid() || ow <= 0 || oh <= 0 {
        return;
    }
    let dia = scale_dpi(CALL_CORNER_RADIUS, dpi).max(2) * 2;
    // SAFETY: `SetWindowRgn` 成功后系统接管 `rgn` 生命周期；失败时立即释放防止 GDI 泄漏。
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, ow + 1, oh + 1, dia, dia);
        if !rgn.is_invalid() && SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
}

fn register_class(hinst: HINSTANCE) -> bool {
    // SAFETY: 标准 Win32 窗口类注册，背景由 `WM_PAINT` 完整填充。
    unsafe {
        crate::register_window_class(
            CLASS_NAME,
            hinst,
            CS_HREDRAW | CS_VREDRAW,
            Some(wnd_proc),
            HBRUSH::default(),
        )
        .is_ok()
    }
}

fn place_near_anchor(kind: ActiveKind, anchor: Point, ow: i32, oh: i32, dpi: i32) -> (i32, i32) {
    let work = work_area_for_point(anchor.x, anchor.y);
    let pet_w = scale_dpi(192, dpi);
    let pet_h = scale_dpi(288, dpi);
    let raw_x = anchor.x.saturating_add((pet_w - ow) / 2);
    let raw_y = match kind {
        // 第三幕直接对齐鱼形铭牌区 (96, 52)，按钮落在铭牌下沿、不遮挡下方纸箱。
        ActiveKind::Nameplate => anchor.y.saturating_add(scale_dpi(18, dpi)),
        ActiveKind::Package | ActiveKind::Call => {
            let gap = scale_dpi(12, dpi);
            let above = anchor.y.saturating_sub(oh).saturating_sub(gap);
            if above >= work.top + scale_dpi(8, dpi) {
                above
            } else {
                anchor.y.saturating_add(pet_h).saturating_add(gap)
            }
        }
    };
    clamp_to_work(raw_x, raw_y, ow, oh, work)
}

pub(super) fn create_window(kind: ActiveKind, anchor: Point) -> Option<OnboardWindow> {
    init_common_controls();
    let dpi = dpi_for_point(anchor.x, anchor.y);
    let ex_style = win_ex_style(kind);
    let (cw, ch) = client_size(kind, false);
    let (ow, oh) = outer_size_for_client(cw, ch, WIN_STYLE, ex_style, dpi);
    let (x, y) = place_near_anchor(kind, anchor, ow, oh, dpi);
    let title = match kind {
        ActiveKind::Package => "猫星寄来一只小猫",
        ActiveKind::Nameplate => "给小猫刻铭牌",
        ActiveKind::Call => "呼叫喵星",
    };
    let title_w = to_wide(title);
    // SAFETY: Win32 控件创建都在当前 UI 线程执行。
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        if !register_class(hinst) {
            return None;
        }
        let hwnd = CreateWindowExW(
            ex_style,
            CLASS_NAME,
            PCWSTR(title_w.as_ptr()),
            WIN_STYLE,
            x,
            y,
            ow,
            oh,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        let (acrylic, backdrop) = match kind {
            ActiveKind::Nameplate => {
                let _ = SetLayeredWindowAttributes(
                    hwnd,
                    COLORREF(NAMEPLATE_COLOR_KEY),
                    0,
                    LWA_COLORKEY,
                );
                (false, None)
            }
            ActiveKind::Package | ActiveKind::Call => {
                if theme::apply_window_acrylic(hwnd) {
                    (true, None)
                } else {
                    apply_call_round_region(hwnd, ow, oh, dpi);
                    (false, theme::capture_blurred_backdrop(hwnd, dpi))
                }
            }
        };
        let mut win = OnboardWindow {
            hwnd,
            dpi,
            fonts: UiFonts::new(dpi),
            title_font: TitleFont::new(dpi),
            brushes: UiBrushes::new(),
            call_input_brush: CallInputBrush::new(),
            key_brush: ColorKeyBrush::new(),
            acrylic,
            backdrop,
            last_call_frame: None,
            kind,
            planet_sel: 0,
            custom: false,
            focused_id: 0,
            last_hint: String::new(),
            last_busy: false,
            last_ask_keep: false,
            last_models_seq: 0,
            models_loading: false,
            models: Vec::new(),
            model_hint: String::new(),
            note_breed_idx: 0,
            note_age_tenths: 0,
            note_breed_label: String::new(),
            note_syncing_age: false,
            note_breed_btn: HWND::default(),
            note_age_edit: HWND::default(),
            note_shuffle_btn: HWND::default(),
            note_confirm_btn: HWND::default(),
            name_edit: HWND::default(),
            name_ok: HWND::default(),
            name_skip: HWND::default(),
            planet_seg: HWND::default(),
            console_btn: HWND::default(),
            key_edit: HWND::default(),
            url_edit: HWND::default(),
            model_edit: HWND::default(),
            model_pick_btn: HWND::default(),
            model_fetch_btn: HWND::default(),
            call_btn: HWND::default(),
            keep_btn: HWND::default(),
            skip_btn: HWND::default(),
        };
        build_children(&mut win, hinst);
        theme::apply_tree_control_themes(hwnd);
        Some(win)
    }
}

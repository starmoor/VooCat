//! 原生 Win32 实时数值调试窗口：双缓冲 GDI 零闪烁展示猫的七项数值、体重、性格与实时状态。
//! 包含饥饿、口渴、疲劳、肥胖、健康、肌肉量、开心、帧率、行为与感知状态。

use std::{cell::RefCell, io, mem::size_of};

use whisker_platform::debug::DebugSnapshot;
use windows::Win32::Foundation::{
    COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY,
    FW_BOLD, FW_NORMAL, FillRect, HBRUSH, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::{to_io, to_wide};

const DEBUG_CLASS: &str = "VooCatDebugWindow";
const WIN_W: i32 = 368;
const WIN_H: i32 = 548;

struct DebugWindow {
    hwnd: HWND,
    font_title: HFONT,
    font_body: HFONT,
    visible: bool,
    snapshot: Option<DebugSnapshot>,
}

impl Drop for DebugWindow {
    fn drop(&mut self) {
        // SAFETY: 窗口与字体均由本结构体独占创建，只在主 UI 线程访问。
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            if !self.font_title.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font_title.0));
                self.font_title = HFONT::default();
            }
            if !self.font_body.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font_body.0));
                self.font_body = HFONT::default();
            }
        }
    }
}

thread_local! {
    static DEBUG_WIN: RefCell<Option<DebugWindow>> = const { RefCell::new(None) };
}

/// 切换调试窗口的显示状态。首次打开时延迟建窗，关闭时只隐藏不销毁。
pub fn toggle() -> io::Result<()> {
    let existing = DEBUG_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(win) = guard.as_mut() {
            // 若窗口被系统或外部销毁，先清理旧句柄再重建。
            // SAFETY: IsWindow 可安全检查任意 HWND 有效性。
            if unsafe { IsWindow(Some(win.hwnd)).as_bool() } {
                win.visible = !win.visible;
                return Some((win.hwnd, win.visible));
            }
            // 失效句柄归零以免 Drop 再次 DestroyWindow。
            win.hwnd = HWND::default();
            *guard = None;
        }
        None
    });

    if let Some((hwnd, visible)) = existing {
        let cmd = if visible { SW_SHOWNA } else { SW_HIDE };
        // SAFETY: 在释放 DEBUG_WIN 借用后再调用 Win32，避免同步消息重入 RefCell。
        unsafe {
            let _ = ShowWindow(hwnd, cmd);
            if visible {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        return Ok(());
    }

    let win = create_window()?;
    let hwnd = win.hwnd;
    DEBUG_WIN.with(|slot| *slot.borrow_mut() = Some(win));
    // SAFETY: 先写入 DEBUG_WIN 再显示，确保首次 WM_PAINT 能读到字体与状态。
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNA);
    }
    Ok(())
}

/// 当前调试窗口是否正在显示。
pub fn is_open() -> bool {
    DEBUG_WIN
        .try_with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|w| w.visible))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// 仅在调试窗口显示时更新快照并触发重绘。
pub fn update(snap: &DebugSnapshot) {
    let hwnd = DEBUG_WIN
        .try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut()
                && let Some(win) = guard.as_mut()
                && win.visible
            {
                win.snapshot = Some(snap.clone());
                return Some(win.hwnd);
            }
            None
        })
        .ok()
        .flatten();
    if let Some(hwnd) = hwnd {
        // SAFETY: 释放 DEBUG_WIN 借用后再请求重绘。
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// 退出前释放调试窗口与 GDI 字体资源。
pub fn destroy() {
    let win = DEBUG_WIN
        .try_with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.take()))
        .ok()
        .flatten();
    // 显式在 RefCell 借用释放之后再触发 Drop(DestroyWindow)。
    drop(win);
}

fn create_window() -> io::Result<DebugWindow> {
    let class = to_wide(DEBUG_CLASS);
    let title = to_wide("VooCat 实时数值调试");
    // SAFETY: 窗口类与字体在失败路径上成对释放。
    unsafe {
        let instance = GetModuleHandleW(None).map_err(to_io)?;
        register_class(&class, HINSTANCE(instance.0))?;
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let x = (work.right - WIN_W - 24).max(work.left);
        let y = work.top + 48;
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            WIN_W,
            WIN_H,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
        .map_err(to_io)?;
        let font_title = create_font(-14, FW_BOLD.0 as i32);
        let font_body = create_font(-13, FW_NORMAL.0 as i32);
        Ok(DebugWindow {
            hwnd,
            font_title,
            font_body,
            visible: true,
            snapshot: None,
        })
    }
}

unsafe fn create_font(height: i32, weight: i32) -> HFONT {
    let face = to_wide("Microsoft YaHei UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
            PCWSTR(face.as_ptr()),
        )
    }
}

unsafe fn register_class(class: &[u16], inst: HINSTANCE) -> io::Result<()> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wndproc),
        hInstance: inst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } != 0 {
        return Ok(());
    }
    let err = unsafe { GetLastError() };
    if err == ERROR_CLASS_ALREADY_EXISTS {
        Ok(())
    } else {
        Err(to_io(windows::core::Error::from(err)))
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // 拦截任何意外 panic，绝不让 unwinding 穿过 Win32 extern "system" 边界。
    std::panic::catch_unwind(|| unsafe { wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = DEBUG_WIN.try_with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut()
                    && let Some(win) = guard.as_mut()
                {
                    win.visible = false;
                }
            });
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint(hwnd) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// RGB 转 Win32 COLORREF (0x00BBGGRR)。
const fn colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe fn fill_rect_color(dc: windows::Win32::Graphics::Gdi::HDC, rect: RECT, color: COLORREF) {
    unsafe {
        let brush: HBRUSH = CreateSolidBrush(color);
        if !brush.is_invalid() {
            let _ = FillRect(dc, &rect, brush);
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }
}

unsafe fn draw_label(
    dc: windows::Win32::Graphics::Gdi::HDC,
    text: &str,
    mut rect: RECT,
    color: COLORREF,
    right_align: bool,
) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let flags = if right_align {
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
    } else {
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
    };
    unsafe {
        SetTextColor(dc, color);
        let _ = DrawTextW(dc, &mut wide, &mut rect, flags);
    }
}

unsafe fn draw_bar(
    dc: windows::Win32::Graphics::Gdi::HDC,
    x: i32,
    y: i32,
    w: i32,
    label: &str,
    value: f32,
    fill_color: COLORREF,
) {
    let label_rect = RECT {
        left: x,
        top: y,
        right: x + 62,
        bottom: y + 18,
    };
    let val_rect = RECT {
        left: x + w - 46,
        top: y,
        right: x + w,
        bottom: y + 18,
    };
    let bar_left = x + 66;
    let bar_right = x + w - 52;
    let bar_top = y + 4;
    let bar_bottom = y + 14;
    let clamped = if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let filled_w = (((bar_right - bar_left).max(0) as f32) * (clamped / 100.0)).round() as i32;

    unsafe {
        draw_label(dc, label, label_rect, colorref(226, 232, 240), false);
        fill_rect_color(
            dc,
            RECT {
                left: bar_left,
                top: bar_top,
                right: bar_right,
                bottom: bar_bottom,
            },
            colorref(44, 48, 58),
        );
        if filled_w > 0 {
            fill_rect_color(
                dc,
                RECT {
                    left: bar_left,
                    top: bar_top,
                    right: bar_left + filled_w,
                    bottom: bar_bottom,
                },
                fill_color,
            );
        }
        draw_label(
            dc,
            &format!("{clamped:5.1}"),
            val_rect,
            colorref(203, 213, 225),
            true,
        );
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = unsafe { BeginPaint(hwnd, &mut ps) };
    if dc.is_invalid() {
        return;
    }
    let mut client = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut client) };
    let cw = client.right - client.left;
    let ch = client.bottom - client.top;
    if cw <= 0 || ch <= 0 {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    }

    let (font_title, font_body, snap) = DEBUG_WIN
        .try_with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|g| {
                    g.as_ref()
                        .map(|w| (w.font_title, w.font_body, w.snapshot.clone()))
                })
                .unwrap_or((HFONT::default(), HFONT::default(), None))
        })
        .unwrap_or((HFONT::default(), HFONT::default(), None));

    // SAFETY: 双缓冲 DC 与位图在函数结束前成对归还与销毁。
    unsafe {
        let mem_dc = CreateCompatibleDC(Some(dc));
        let bmp = CreateCompatibleBitmap(dc, cw, ch);
        if mem_dc.is_invalid() || bmp.is_invalid() {
            if !bmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
            if !mem_dc.is_invalid() {
                let _ = DeleteDC(mem_dc);
            }
            let _ = EndPaint(hwnd, &ps);
            return;
        }
        let old_bmp = SelectObject(mem_dc, HGDIOBJ(bmp.0));
        SetBkMode(mem_dc, TRANSPARENT);
        fill_rect_color(mem_dc, client, colorref(26, 28, 35));

        let pad = 16;
        let inner_w = cw - pad * 2;
        let mut y = 12;

        let old_font = if !font_title.is_invalid() {
            SelectObject(mem_dc, HGDIOBJ(font_title.0))
        } else {
            HGDIOBJ::default()
        };

        if let Some(s) = &snap {
            draw_label(
                mem_dc,
                &format!("{}  ·  {}", s.id, s.behavior),
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 22,
                },
                colorref(251, 191, 36),
                false,
            );
            draw_label(
                mem_dc,
                &format!("{:.0} FPS", s.fps),
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 22,
                },
                colorref(110, 231, 183),
                true,
            );
            y += 28;

            if !font_body.is_invalid() {
                SelectObject(mem_dc, HGDIOBJ(font_body.0));
            }

            // 分隔线
            fill_rect_color(
                mem_dc,
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 1,
                },
                colorref(54, 60, 74),
            );
            y += 8;

            // 一、生理与状态数值
            let section_color = colorref(148, 163, 184);
            draw_label(
                mem_dc,
                "生理与状态 (0-100)",
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 18,
                },
                section_color,
                false,
            );
            draw_label(
                mem_dc,
                &format!("体重 {:.2} kg  情绪 {:+.2}", s.body_weight_kg, s.mood),
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 18,
                },
                colorref(248, 250, 252),
                true,
            );
            y += 24;

            let bars = [
                ("饥饿", s.hunger, colorref(249, 115, 22)),
                ("口渴", s.thirst, colorref(56, 189, 248)),
                ("疲劳", s.fatigue, colorref(167, 139, 250)),
                ("肥胖", s.fatness, colorref(251, 191, 36)),
                ("健康", s.health, colorref(52, 211, 153)),
                ("肌肉量", s.muscle, colorref(244, 114, 182)),
                ("开心", s.happiness, colorref(250, 204, 21)),
            ];
            for (name, val, col) in bars {
                draw_bar(mem_dc, pad, y, inner_w, name, val, col);
                y += 24;
            }

            y += 6;
            fill_rect_color(
                mem_dc,
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 1,
                },
                colorref(54, 60, 74),
            );
            y += 8;

            // 二、性格维度
            draw_label(
                mem_dc,
                &format!("性格：{}", s.personality_label),
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 18,
                },
                colorref(248, 250, 252),
                false,
            );
            y += 22;
            let p_bars = [
                ("活泼", s.lively, colorref(251, 146, 60)),
                ("粘人", s.affectionate, colorref(244, 114, 182)),
                ("好奇", s.curious, colorref(96, 165, 250)),
                ("慵懒", s.chill, colorref(148, 163, 184)),
            ];
            for (name, val, col) in p_bars {
                draw_bar(mem_dc, pad, y, inner_w, name, val, col);
                y += 22;
            }

            y += 6;
            fill_rect_color(
                mem_dc,
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 1,
                },
                colorref(54, 60, 74),
            );
            y += 8;

            // 三、运行与感知状态
            let mem_str = match (s.working_set_mb, s.private_mb) {
                (Some(ws), Some(pv)) => format!("内存 {ws:.1} MB (私有 {pv:.1} MB)"),
                _ => "内存 —".into(),
            };
            let focus_str = s.focus_app.as_deref().unwrap_or("无");
            let lines = [
                format!("姿态：{}   缩放：{:.2}x", s.mode, s.scale),
                format!("坐标：({}, {})   同伴：{} 只", s.pos.0, s.pos.1, s.peers),
                format!("在场：{}   工作：{} 分钟", s.presence, s.work_minutes),
                format!("前台：{}   捂眼：{}", focus_str, s.cover_phase),
                mem_str,
            ];
            for line in lines {
                draw_label(
                    mem_dc,
                    &line,
                    RECT {
                        left: pad,
                        top: y,
                        right: pad + inner_w,
                        bottom: y + 18,
                    },
                    colorref(203, 213, 225),
                    false,
                );
                y += 20;
            }
        } else {
            draw_label(
                mem_dc,
                "等待下一帧数值快照…",
                RECT {
                    left: pad,
                    top: y,
                    right: pad + inner_w,
                    bottom: y + 24,
                },
                colorref(203, 213, 225),
                false,
            );
        }

        if !old_font.is_invalid() {
            SelectObject(mem_dc, old_font);
        }
        let _ = BitBlt(dc, 0, 0, cw, ch, Some(mem_dc), 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem_dc);
        let _ = EndPaint(hwnd, &ps);
    }
}

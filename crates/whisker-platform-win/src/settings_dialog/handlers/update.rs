//! 设置面板「软件更新」分页：支持自定义更新链接、后台检查新版本、展示发行说明与一键下载热替换更新。

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
    thread,
};

use whisker_platform::settings::{
    UpdateAction, UpdateActionOutcome, UpdateCheckOutcome, UpdateReleaseInfo,
};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, PostMessageW, SW_SHOWNORMAL, SetWindowTextW,
    WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

use crate::{to_wide, ui::SurfaceRole};

use super::super::*;
use super::controls::{
    Builder, R_UPDATE_NOTES, R_UPDATE_URL, SS_ENDELLIPSIS_VAL, SS_NOPREFIX_VAL, br,
};

const ES_READONLY_VAL: u32 = 0x0800;

struct UpdateResultItem {
    session_id: u64,
    seq: u64,
    result: Result<UpdateActionOutcome, String>,
}

static UPDATE_RESULTS: OnceLock<Mutex<VecDeque<UpdateResultItem>>> = OnceLock::new();
static UPDATE_PROGRESS_TEXT: OnceLock<Mutex<Option<(u64, u64, String)>>> = OnceLock::new();

fn result_queue() -> &'static Mutex<VecDeque<UpdateResultItem>> {
    UPDATE_RESULTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn progress_slot() -> &'static Mutex<Option<(u64, u64, String)>> {
    UPDATE_PROGRESS_TEXT.get_or_init(|| Mutex::new(None))
}

pub(in crate::settings_dialog) fn clear_results() {
    whisker_platform::settings::set_update_progress_reporter(None);
    if let Ok(mut q) = result_queue().lock() {
        q.clear();
    }
    if let Ok(mut slot) = progress_slot().lock() {
        *slot = None;
    }
}

pub(in crate::settings_dialog) unsafe fn populate_update_card(b: &Builder) {
    let cfg = whisker_platform::settings::update_config();
    let ver_label = if cfg.current_version.is_empty() {
        "当前版本：未知".to_string()
    } else {
        format!("当前版本：v{}", cfg.current_version)
    };
    let url_cue = if cfg.default_url.is_empty() {
        "填入 GitHub 仓库、Releases API 或自定义 JSON 链接".to_string()
    } else {
        format!("留空默认：{}", cfg.default_url)
    };
    let hint = if cfg.default_url.is_empty() {
        "支持 GitHub 仓库地址、Releases API 或自定义 JSON 清单（含 version / download_url）"
    } else {
        "留空默认检查 GitHub Releases；也可填自定义仓库、镜像 API 或 JSON 清单"
    };

    unsafe {
        // Card 0: 版本与更新源
        b.label(ID_SEC_UPDATE, &ver_label, br(212, 60, 260, 20), true);
        let _ = b.button(
            ID_UPDATE_CHECK,
            "检查更新",
            br(540, 56, 94, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let install_btn = b.button(
            ID_UPDATE_INSTALL,
            "下载并更新",
            br(642, 56, 102, 26),
            ButtonKind::Primary,
            SurfaceRole::Card,
        );
        let _ = EnableWindow(install_btn, false);

        b.toggle(
            ID_UPDATE_AUTO_CHECK,
            "启动时自动静默检查更新",
            br(212, 100, 532, 26),
            cfg.auto_check,
        );
        b.label(ID_LBL_UPDATE_URL, "更新链接", br(212, 148, 68, 18), false);
        b.edit(
            ID_UPDATE_URL,
            &cfg.custom_url,
            R_UPDATE_URL,
            ES_AUTOHSCROLL as u32,
            &url_cue,
        );
        b.label_with(
            ID_UPDATE_URL_HINT,
            hint,
            br(212, 180, 532, 30),
            b.fonts.caption,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );

        // Card 1: 更新状态与发行说明
        b.label(
            ID_SEC_UPDATE_NOTES,
            "更新状态与发行说明",
            br(212, 244, 240, 18),
            true,
        );
        let open_btn = b.button(
            ID_UPDATE_OPEN_PAGE,
            "打开发布页",
            br(642, 240, 102, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        let _ = EnableWindow(open_btn, false);
        b.label_with(
            ID_UPDATE_STATUS,
            "点击「检查更新」查看是否有新版本。",
            br(212, 286, 532, 20),
            b.fonts.body,
            SS_NOPREFIX_VAL | SS_ENDELLIPSIS_VAL,
        );
        b.edit(
            ID_UPDATE_NOTES,
            "",
            R_UPDATE_NOTES,
            ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL.0 | ES_READONLY_VAL,
            "检查到新版本后将在此显示更新日志…",
        );
    }
}

unsafe fn set_text(hwnd: HWND, id: i32, text: &str) {
    if let Some(ctrl) = unsafe { get_ctrl(hwnd, id) } {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}

unsafe fn set_enabled(hwnd: HWND, id: i32, enabled: bool) {
    if let Some(ctrl) = unsafe { get_ctrl(hwnd, id) } {
        unsafe {
            let _ = EnableWindow(ctrl, enabled);
        }
    }
}

fn format_size(bytes: Option<u64>) -> String {
    match bytes {
        Some(b) if b >= 1024 * 1024 => format!("（{:.1} MB）", b as f64 / (1024.0 * 1024.0)),
        Some(b) if b >= 1024 => format!("（{:.0} KB）", b as f64 / 1024.0),
        _ => String::new(),
    }
}

fn spawn_action(hwnd: HWND, action: UpdateAction, busy_status: &str) {
    let Some(handler) = whisker_platform::settings::update_handler() else {
        unsafe { set_text(hwnd, ID_UPDATE_STATUS, "当前环境暂不支持自动更新。") };
        return;
    };
    let meta = with_active(|s| {
        if s.update_busy {
            return None;
        }
        s.update_busy = true;
        s.update_seq = s.update_seq.wrapping_add(1);
        Some((s.session_id, s.update_seq))
    })
    .flatten();
    let Some((session_id, seq)) = meta else {
        return;
    };

    unsafe {
        set_enabled(hwnd, ID_UPDATE_CHECK, false);
        set_enabled(hwnd, ID_UPDATE_INSTALL, false);
        set_text(hwnd, ID_UPDATE_STATUS, busy_status);
    }

    let hwnd_raw = hwnd.0 as usize;
    whisker_platform::settings::set_update_progress_reporter(Some(Arc::new(move |msg: String| {
        if let Ok(mut slot) = progress_slot().lock() {
            *slot = Some((session_id, seq, msg));
        }
        let target = HWND(hwnd_raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(target), WM_UPDATE_PROGRESS, WPARAM(0), LPARAM(0));
        }
    })));

    let _ = thread::Builder::new()
        .name("voocat-updater-ui".into())
        .spawn(move || {
            let result = handler(action);
            whisker_platform::settings::set_update_progress_reporter(None);
            if let Ok(mut q) = result_queue().lock() {
                q.push_back(UpdateResultItem {
                    session_id,
                    seq,
                    result,
                });
            }
            let target = HWND(hwnd_raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(target), WM_UPDATE_DONE, WPARAM(0), LPARAM(0));
            }
        });
}

/// 点击「检查更新」：先同步保存当前自定义更新链接，再在后台线程请求检查。
pub(super) unsafe fn handle_check_updates(hwnd: HWND) {
    let custom_url = unsafe { read_text(hwnd, ID_UPDATE_URL) };
    let auto_check = unsafe { is_checked(hwnd, ID_UPDATE_AUTO_CHECK) };
    if let Some(handler) = whisker_platform::settings::update_handler()
        && let Err(e) = handler(UpdateAction::SaveConfig {
            custom_url: custom_url.clone(),
            auto_check,
        })
    {
        unsafe { set_text(hwnd, ID_UPDATE_STATUS, &format!("更新链接无效：{e}")) };
        return;
    }
    spawn_action(
        hwnd,
        UpdateAction::CheckNow { custom_url },
        "正在检查新版本，请稍候…",
    );
}

/// 点击「下载并更新」：在后台线程下载、校验 SHA-256 并执行替换重启。
pub(super) unsafe fn handle_install_update(hwnd: HWND) {
    let release: Option<UpdateReleaseInfo> = with_active(|s| s.update_release.clone()).flatten();
    let Some(info) = release else {
        unsafe {
            set_text(hwnd, ID_UPDATE_STATUS, "请先点击「检查更新」获取最新版本。")
        };
        return;
    };
    spawn_action(
        hwnd,
        UpdateAction::DownloadAndInstall {
            version: info.version.clone(),
            download_url: info.download_url,
            sha256_url: info.sha256_url,
            inline_sha256: info.inline_sha256,
        },
        &format!("正在下载 v{} 并校验 SHA-256，请勿关闭程序…", info.version),
    );
}

/// 点击「打开发布页」：使用默认浏览器打开当前版本的发布详情页。
pub(super) unsafe fn handle_open_release_page(hwnd: HWND) {
    let url = with_active(|s| s.update_release.as_ref().and_then(|r| r.page_url.clone())).flatten();
    let Some(url) = url else {
        return;
    };
    let wide = to_wide(&url);
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// 收到后台更新线程推送的阶段/下载进度后实时刷新状态文案。
pub(super) unsafe fn handle_update_progress(hwnd: HWND) {
    let latest = progress_slot().lock().ok().and_then(|mut s| s.take());
    let Some((sid, seq, text)) = latest else {
        return;
    };
    let matches_active =
        with_active(|s| s.update_busy && s.session_id == sid && s.update_seq == seq)
            .unwrap_or(false);
    if matches_active {
        unsafe { set_text(hwnd, ID_UPDATE_STATUS, &text) };
    }
}

/// 收到后台更新线程回包后刷新界面状态、发行说明与按钮可用性。
pub(super) unsafe fn handle_update_done(hwnd: HWND) {
    let items: Vec<UpdateResultItem> = result_queue()
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default();
    let cur_meta = with_active(|s| (s.session_id, s.update_seq));
    let Some((session_id, cur_seq)) = cur_meta else {
        return;
    };
    for item in items {
        if item.session_id != session_id || item.seq != cur_seq {
            continue;
        }
        with_active(|s| s.update_busy = false);
        unsafe { set_enabled(hwnd, ID_UPDATE_CHECK, true) };
        match item.result {
            Ok(UpdateActionOutcome::ConfigSaved) => {}
            Ok(UpdateActionOutcome::Checked(UpdateCheckOutcome::UpToDate {
                current_version,
                latest_version,
            })) => {
                with_active(|s| s.update_release = None);
                unsafe {
                    set_enabled(hwnd, ID_UPDATE_INSTALL, false);
                    set_enabled(hwnd, ID_UPDATE_OPEN_PAGE, false);
                    set_text(
                        hwnd,
                        ID_UPDATE_STATUS,
                        &format!(
                            "已是最新版本（当前 v{current_version}，远端 v{latest_version}）。"
                        ),
                    );
                    set_text(hwnd, ID_UPDATE_NOTES, "");
                }
            }
            Ok(UpdateActionOutcome::Checked(UpdateCheckOutcome::Available(info))) => {
                let status = format!(
                    "发现新版本 v{}{}",
                    info.version,
                    format_size(info.asset_size)
                );
                let notes = if info.notes.is_empty() {
                    "该版本未附带更新说明。".to_string()
                } else {
                    info.notes.replace('\n', "\r\n")
                };
                let has_page = info.page_url.is_some();
                with_active(|s| s.update_release = Some(info));
                unsafe {
                    set_enabled(hwnd, ID_UPDATE_INSTALL, true);
                    set_enabled(hwnd, ID_UPDATE_OPEN_PAGE, has_page);
                    set_text(hwnd, ID_UPDATE_STATUS, &status);
                    set_text(hwnd, ID_UPDATE_NOTES, &notes);
                }
            }
            Ok(UpdateActionOutcome::Installed {
                version,
                restart_requested,
            }) => {
                let msg = if restart_requested {
                    format!("v{version} 已校验替换完成，正在重启 VooCat…")
                } else {
                    format!("v{version} 已下载校验并暂存完成。")
                };
                unsafe {
                    set_enabled(hwnd, ID_UPDATE_INSTALL, false);
                    set_text(hwnd, ID_UPDATE_STATUS, &msg);
                }
                if restart_requested {
                    with_active(|s| s.done = true);
                }
            }
            Err(err) => {
                let has_release = with_active(|s| s.update_release.is_some()).unwrap_or(false);
                unsafe {
                    set_enabled(hwnd, ID_UPDATE_INSTALL, has_release);
                    set_text(hwnd, ID_UPDATE_STATUS, &format!("检查/更新失败：{err}"));
                }
            }
        }
    }
}

/// 点击「保存」时将当前自定义更新链接与自动检查开关同步持久化。
pub(in crate::settings_dialog) unsafe fn save_update_config(hwnd: HWND) -> Result<(), String> {
    let Some(handler) = whisker_platform::settings::update_handler() else {
        return Ok(());
    };
    let custom_url = unsafe { read_text(hwnd, ID_UPDATE_URL) };
    let auto_check = unsafe { is_checked(hwnd, ID_UPDATE_AUTO_CHECK) };
    handler(UpdateAction::SaveConfig {
        custom_url,
        auto_check,
    })
    .map(|_| ())
}

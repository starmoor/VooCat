//! 设置面板「软件更新」分页：支持自定义更新链接、后台检查新版本、展示发行说明、一键下载热替换与取消下载；
//! 更新进度与发行信息存储在进程级状态中，关闭再重开设置窗口时会自动回填当前下载进度与状态。

use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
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
const DEFAULT_STATUS_TEXT: &str = "点击「检查更新」查看是否有新版本。";

#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdatePhase {
    Idle,
    Checking,
    Downloading,
    Cancelling,
}

#[derive(Clone)]
struct UpdateUiState {
    seq: u64,
    phase: UpdatePhase,
    status_text: String,
    release: Option<UpdateReleaseInfo>,
    pending_restart: bool,
}

impl Default for UpdateUiState {
    fn default() -> Self {
        Self {
            seq: 0,
            phase: UpdatePhase::Idle,
            status_text: DEFAULT_STATUS_TEXT.to_string(),
            release: None,
            pending_restart: false,
        }
    }
}

static ACTIVE_UPDATE_HWND: AtomicUsize = AtomicUsize::new(0);
static UPDATE_STATE: OnceLock<Mutex<UpdateUiState>> = OnceLock::new();

fn update_state() -> &'static Mutex<UpdateUiState> {
    UPDATE_STATE.get_or_init(|| Mutex::new(UpdateUiState::default()))
}

fn post_to_active(msg: u32) {
    let raw = ACTIVE_UPDATE_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let target = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(target), msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// 关闭设置窗口时仅解绑当前窗口句柄，保留进程级更新进度与后台下载通道，以便重开设置窗口时无缝续显。
pub(in crate::settings_dialog) fn detach_window() {
    ACTIVE_UPDATE_HWND.store(0, Ordering::Release);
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
            DEFAULT_STATUS_TEXT,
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

    if let Some(hwnd) = with_active(|s| s.hwnd)
        && !hwnd.is_invalid()
    {
        ACTIVE_UPDATE_HWND.store(hwnd.0 as usize, Ordering::Release);
        unsafe { sync_controls(hwnd, true) };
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

fn format_notes(release: Option<&UpdateReleaseInfo>) -> String {
    let Some(info) = release else {
        return String::new();
    };
    if info.notes.is_empty() {
        "该版本未附带更新说明。".to_string()
    } else {
        info.notes.replace('\n', "\r\n")
    }
}

/// 将进程级更新状态同步回当前打开的设置面板控件。
unsafe fn sync_controls(hwnd: HWND, update_notes: bool) {
    let snapshot = update_state()
        .lock()
        .map(|st| st.clone())
        .unwrap_or_default();

    let (install_label, install_enabled) = match snapshot.phase {
        UpdatePhase::Downloading => ("取消下载", true),
        UpdatePhase::Cancelling => ("正在取消…", false),
        UpdatePhase::Checking => ("下载并更新", false),
        UpdatePhase::Idle => (
            "下载并更新",
            snapshot.release.is_some() && !snapshot.pending_restart,
        ),
    };
    let check_enabled = snapshot.phase == UpdatePhase::Idle && !snapshot.pending_restart;
    let open_enabled = snapshot
        .release
        .as_ref()
        .and_then(|r| r.page_url.as_ref())
        .is_some();

    unsafe {
        set_enabled(hwnd, ID_UPDATE_CHECK, check_enabled);
        set_text(hwnd, ID_UPDATE_INSTALL, install_label);
        set_enabled(hwnd, ID_UPDATE_INSTALL, install_enabled);
        set_enabled(hwnd, ID_UPDATE_OPEN_PAGE, open_enabled);
        set_text(hwnd, ID_UPDATE_STATUS, &snapshot.status_text);
        if update_notes {
            set_text(
                hwnd,
                ID_UPDATE_NOTES,
                &format_notes(snapshot.release.as_ref()),
            );
        }
    }
}

fn spawn_action(hwnd: HWND, action: UpdateAction, phase: UpdatePhase, busy_status: &str) {
    let Some(handler) = whisker_platform::settings::update_handler() else {
        if let Ok(mut st) = update_state().lock() {
            st.status_text = "当前环境暂不支持自动更新。".to_string();
        }
        unsafe { sync_controls(hwnd, false) };
        return;
    };

    let seq = {
        let Ok(mut st) = update_state().lock() else {
            return;
        };
        if st.phase != UpdatePhase::Idle || st.pending_restart {
            return;
        }
        st.phase = phase;
        st.seq = st.seq.wrapping_add(1);
        st.status_text = busy_status.to_string();
        st.seq
    };

    unsafe { sync_controls(hwnd, false) };

    whisker_platform::settings::set_update_progress_reporter(Some(Arc::new(move |msg: String| {
        let should_post = if let Ok(mut st) = update_state().lock() {
            if st.seq == seq && matches!(st.phase, UpdatePhase::Checking | UpdatePhase::Downloading)
            {
                st.status_text = msg;
                true
            } else {
                false
            }
        } else {
            false
        };
        if should_post {
            post_to_active(WM_UPDATE_PROGRESS);
        }
    })));

    let _ = thread::Builder::new()
        .name("voocat-updater-ui".into())
        .spawn(move || {
            let result = handler(action);
            whisker_platform::settings::set_update_progress_reporter(None);
            if let Ok(mut st) = update_state().lock()
                && st.seq == seq
            {
                st.phase = UpdatePhase::Idle;
                match result {
                    Ok(UpdateActionOutcome::ConfigSaved) => {}
                    Ok(UpdateActionOutcome::Checked(UpdateCheckOutcome::UpToDate {
                        current_version,
                        latest_version,
                    })) => {
                        st.release = None;
                        st.status_text = format!(
                            "已是最新版本（当前 v{current_version}，远端 v{latest_version}）。"
                        );
                    }
                    Ok(UpdateActionOutcome::Checked(UpdateCheckOutcome::Available(info))) => {
                        st.status_text = format!(
                            "发现新版本 v{}{}",
                            info.version,
                            format_size(info.asset_size)
                        );
                        st.release = Some(info);
                    }
                    Ok(UpdateActionOutcome::Installed {
                        version,
                        restart_requested,
                    }) => {
                        st.pending_restart = restart_requested;
                        st.status_text = if restart_requested {
                            format!("v{version} 已校验替换完成，正在重启 VooCat…")
                        } else {
                            format!("v{version} 已下载校验并暂存完成。")
                        };
                    }
                    Ok(UpdateActionOutcome::Cancelled) => {
                        st.status_text = "已取消下载。".to_string();
                    }
                    Err(err) => {
                        st.status_text = format!("检查/更新失败：{err}");
                    }
                }
            }
            post_to_active(WM_UPDATE_DONE);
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
        if let Ok(mut st) = update_state().lock() {
            st.status_text = format!("更新链接无效：{e}");
        }
        unsafe { sync_controls(hwnd, false) };
        return;
    }
    spawn_action(
        hwnd,
        UpdateAction::CheckNow { custom_url },
        UpdatePhase::Checking,
        "正在检查新版本，请稍候…",
    );
}

/// 点击「下载并更新 / 取消下载」：空闲时启动后台下载热替换；下载中再次点击则请求取消下载。
pub(super) unsafe fn handle_install_update(hwnd: HWND) {
    let action_state = update_state().lock().ok().map(|mut st| match st.phase {
        UpdatePhase::Downloading => {
            st.phase = UpdatePhase::Cancelling;
            st.status_text = "正在取消下载…".to_string();
            (true, None)
        }
        UpdatePhase::Idle if !st.pending_restart => (false, st.release.clone()),
        _ => (false, None),
    });

    let Some((cancelling, release)) = action_state else {
        return;
    };
    if cancelling {
        whisker_platform::settings::request_update_cancel();
        unsafe { sync_controls(hwnd, false) };
        return;
    }
    let Some(info) = release else {
        if let Ok(mut st) = update_state().lock()
            && st.phase == UpdatePhase::Idle
        {
            st.status_text = "请先点击「检查更新」获取最新版本。".to_string();
        }
        unsafe { sync_controls(hwnd, false) };
        return;
    };

    whisker_platform::settings::reset_update_cancel();
    spawn_action(
        hwnd,
        UpdateAction::DownloadAndInstall {
            version: info.version.clone(),
            download_url: info.download_url,
            sha256_url: info.sha256_url,
            inline_sha256: info.inline_sha256,
        },
        UpdatePhase::Downloading,
        &format!("正在下载 v{} 并校验 SHA-256，请勿关闭程序…", info.version),
    );
}

/// 点击「打开发布页」：使用默认浏览器打开当前版本的发布详情页。
pub(super) unsafe fn handle_open_release_page(hwnd: HWND) {
    let url = update_state()
        .lock()
        .ok()
        .and_then(|st| st.release.as_ref().and_then(|r| r.page_url.clone()));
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
    let text = update_state().lock().ok().and_then(|st| {
        matches!(st.phase, UpdatePhase::Checking | UpdatePhase::Downloading)
            .then(|| st.status_text.clone())
    });
    if let Some(text) = text {
        unsafe { set_text(hwnd, ID_UPDATE_STATUS, &text) };
    }
}

/// 收到后台更新线程回包后刷新界面状态、发行说明与按钮可用性。
pub(super) unsafe fn handle_update_done(hwnd: HWND) {
    unsafe { sync_controls(hwnd, true) };
    let restart = update_state()
        .lock()
        .ok()
        .is_some_and(|st| st.pending_restart);
    if restart {
        with_active(|s| s.done = true);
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

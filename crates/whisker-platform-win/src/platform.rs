//! WinPlatform：把会话、内存、时区、显示器、光标拼起来交给 Platform trait。

use std::io;

use whisker_core::geom::Point;
use whisker_core::time::UnixMs;
use whisker_platform::info::{MemoryInfo, Monitor, SessionInfo};
use whisker_platform::platform::Platform;

use crate::{input, memory, monitors, session, timezone};

#[derive(Debug, Clone, Copy, Default)]
pub struct WinPlatform;

impl Platform for WinPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn capabilities(&self) -> whisker_platform::capabilities::PlatformCapabilities {
        let (major, minor, build) = crate::compat::windows_version();
        let dwm = crate::compat::is_dwm_composition_enabled();
        whisker_platform::capabilities::PlatformCapabilities::from_windows_version(
            major, minor, build, dwm,
        )
    }

    fn session(&self) -> io::Result<SessionInfo> {
        session::session_info()
    }

    fn memory(&self) -> io::Result<MemoryInfo> {
        memory::memory_info()
    }

    fn local_offset_secs(&self, unix: UnixMs) -> i32 {
        timezone::local_offset_secs(unix)
    }

    fn monitors(&self) -> io::Result<Vec<Monitor>> {
        monitors::monitors()
    }

    fn cursor_pos(&self) -> io::Result<Point> {
        input::cursor_pos()
    }

    fn open_surface(
        &self,
        pos: Point,
        size: Point,
    ) -> io::Result<Box<dyn whisker_platform::surface::Surface>> {
        crate::window::init_dpi()?;
        let window = crate::window::LayeredWindow::create(pos.x, pos.y, size.x, size.y)?;
        Ok(Box::new(window))
    }

    fn open_control(
        &self,
        id: &str,
    ) -> io::Result<Box<dyn whisker_platform::platform::ControlListener>> {
        crate::pipe::PipeServer::create(id)
            .map(|server| Box::new(server) as Box<dyn whisker_platform::platform::ControlListener>)
    }

    fn control_request(&self, id: &str, line: &str) -> io::Result<String> {
        crate::pipe::request(id, line)
    }

    fn capture_region(
        &self,
        region: whisker_core::geom::Rect,
    ) -> io::Result<whisker_render::frame::Frame> {
        crate::capture::capture_region(region)
    }

    fn left_button_down(&self) -> io::Result<bool> {
        input::left_button_down()
    }

    fn foreground(&self) -> io::Result<Option<whisker_platform::info::ForegroundInfo>> {
        Ok(crate::focus::foreground())
    }

    fn focused_is_password(&self) -> io::Result<bool> {
        Ok(crate::focus::focused_is_password())
    }

    fn visible_windows(&self) -> io::Result<Vec<whisker_platform::info::RawWindow>> {
        crate::desktop::visible()
    }

    fn window_rect(&self, id: u64) -> io::Result<Option<whisker_platform::info::TrackedWindow>> {
        crate::desktop::window_rect(id)
    }

    fn last_input_ms(&self) -> io::Result<u64> {
        crate::idle::idle_ms()
    }

    fn boot_time(&self) -> io::Result<whisker_core::time::UnixMs> {
        // SAFETY: 只读系统滴答数。
        let ticks = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Ok(whisker_core::time::UnixMs(now_ms.saturating_sub(ticks)))
    }

    fn try_lock(
        &self,
        name: &str,
    ) -> io::Result<Option<Box<dyn whisker_platform::platform::NamedLock>>> {
        Ok(crate::locks::try_acquire(name)?
            .map(|lock| Box::new(lock) as Box<dyn whisker_platform::platform::NamedLock>))
    }

    fn autostart_status(&self) -> io::Result<bool> {
        crate::autostart::is_enabled()
    }

    fn set_autostart(&self, enabled: bool) -> io::Result<()> {
        crate::autostart::set_enabled(enabled)
    }

    fn open_settings_dialog(
        &self,
        view: &whisker_platform::settings::SettingsView,
    ) -> io::Result<Option<whisker_platform::settings::SettingsPatch>> {
        crate::settings_dialog::show(view)
    }

    fn open_settings_modeless(
        &self,
        view: &whisker_platform::settings::SettingsView,
    ) -> io::Result<bool> {
        crate::settings_dialog::open_modeless(view)?;
        Ok(true)
    }

    fn poll_settings_modeless(&self) -> Option<Option<whisker_platform::settings::SettingsPatch>> {
        crate::settings_dialog::poll_result()
    }

    fn toggle_debug_window(&self) -> io::Result<()> {
        crate::debug_window::toggle()
    }

    fn is_debug_window_open(&self) -> bool {
        crate::debug_window::is_open()
    }

    fn update_debug_window(&self, snap: &whisker_platform::debug::DebugSnapshot) {
        crate::debug_window::update(snap);
    }

    fn drain_debug_actions(&self) -> Vec<whisker_platform::debug::DebugAction> {
        crate::debug_window::drain_actions()
    }

    fn sync_onboard_ui(&self, mode: &whisker_platform::onboard::OnboardUiMode) {
        crate::onboard_input::sync(mode);
    }

    fn drain_onboard_ui_actions(&self) -> Vec<whisker_platform::onboard::OnboardUiAction> {
        crate::onboard_input::drain_actions()
    }

    fn focus_onboard_nameplate(&self) {
        crate::onboard_input::focus_nameplate();
    }

    fn play_sound(&self, cue: whisker_core::sound::SoundCue, gain: f32, volume: u8, muted: bool) {
        crate::audio::play(cue, gain, volume, muted);
    }

    fn open_chat_input(&self, anchor: Point, hint: &str) -> io::Result<()> {
        crate::chat_input::open(anchor, hint)
    }

    fn close_chat_input(&self) {
        crate::chat_input::destroy();
    }

    fn update_chat_input(&self, busy: bool, hint: &str) {
        crate::chat_input::update(busy, hint);
    }

    fn drain_chat_input(&self) -> Vec<String> {
        crate::chat_input::drain_submissions()
    }

    fn apply_ui_theme(&self, preset: &str) {
        let resolved = whisker_render::ui::UiThemeSpec::parse(preset).unwrap_or_default();
        let _ = crate::ui::theme::set_spec(resolved);
    }

    fn open_cat_attributes(
        &self,
        view: &whisker_platform::cat_attributes::CatAttributesView,
    ) -> io::Result<Option<String>> {
        crate::cat_attributes_dialog::show(view)
    }

    fn open_cat_attributes_modeless(
        &self,
        view: &whisker_platform::cat_attributes::CatAttributesView,
    ) -> io::Result<bool> {
        crate::cat_attributes_dialog::open_modeless(view)?;
        Ok(true)
    }

    fn show_tray_status_card(&self, view: &whisker_platform::cat_attributes::CatAttributesView) {
        let anchor = crate::window::tray_icon_rect();
        crate::cat_attributes_dialog::show_hover(view, anchor);
    }

    fn hide_tray_status_card(&self) {
        crate::cat_attributes_dialog::hide_hover();
    }

    fn supports_standalone_bubble(&self) -> bool {
        true
    }

    fn sync_speech_bubble(
        &self,
        pos: Point,
        frame: &whisker_render::frame::Frame,
        clickable: bool,
    ) -> io::Result<()> {
        crate::bubble_window::sync(pos, frame, clickable)
    }

    fn move_speech_bubble(&self, pos: Point) -> io::Result<()> {
        crate::bubble_window::move_to(pos)
    }

    fn hide_speech_bubble(&self) {
        crate::bubble_window::hide();
    }

    fn drain_speech_bubble_clicks(&self) -> Vec<Point> {
        crate::bubble_window::drain_clicks()
    }
}

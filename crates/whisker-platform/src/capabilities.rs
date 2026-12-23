//! 跨平台只读能力契约：按系统版本与运行时权限分级描述视觉材质、DPI、深浅色与系统集成上限。

/// 操作系统家族与运行时版本快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsFamily {
    /// Windows 家族（含主/次版本与内部构建号，如 Win11 为 `10.0.22000+`）。
    Windows { major: u32, minor: u32, build: u32 },
    /// macOS 家族（主/次版本，如 Sonoma `14.x`）。
    MacOs { major: u32, minor: u32 },
    /// 无头测试与离线渲染环境。
    Headless,
}

/// 窗口背景材质能力分级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropTier {
    /// Win11 22000+ Mica/Acrylic 或 macOS `NSVisualEffectView`。
    SystemBackdrop,
    /// Win10 / Win8 DWM 合成开启时的不透明主题面板与深色标题栏。
    ThemedOpaque,
    /// Win7（含 Classic/无 Aero）或无合成环境：纯色自绘卡片，禁止扩展玻璃边框。
    SolidFallback,
}

/// DPI 感知与缩放能力分级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpiTier {
    /// Win10 1703（15063+）Per-Monitor V2 或 macOS BackingScaleFactor。
    PerMonitorV2,
    /// Win8.1 / Win10 早期 Per-Monitor V1。
    PerMonitorV1,
    /// Win7 / Win8.0 / Headless System DPI。
    SystemDpi,
}

/// 跨平台只读能力快照，由各平台后端启动时探测一次并缓存。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub os: OsFamily,
    pub backdrop_tier: BackdropTier,
    pub dpi_tier: DpiTier,
    pub native_rounded_corners: bool,
    pub custom_caption_colors: bool,
    pub system_dark_mode_detect: bool,
    pub window_cloaking_api: bool,
    pub global_input_observe: bool,
    pub screen_capture_allowed: bool,
}

impl Default for PlatformCapabilities {
    fn default() -> Self {
        Self::headless()
    }
}

impl PlatformCapabilities {
    /// 构造无头环境的保底能力快照。
    pub const fn headless() -> Self {
        Self {
            os: OsFamily::Headless,
            backdrop_tier: BackdropTier::SolidFallback,
            dpi_tier: DpiTier::SystemDpi,
            native_rounded_corners: false,
            custom_caption_colors: false,
            system_dark_mode_detect: false,
            window_cloaking_api: false,
            global_input_observe: false,
            screen_capture_allowed: false,
        }
    }

    /// 按 Windows 内核版本号与 DWM 合成开关推导分级能力。
    pub const fn from_windows_version(
        major: u32,
        minor: u32,
        build: u32,
        dwm_composition: bool,
    ) -> Self {
        let os = OsFamily::Windows {
            major,
            minor,
            build,
        };
        if major > 10 || (major == 10 && build >= 22000) {
            Self {
                os,
                backdrop_tier: if dwm_composition {
                    BackdropTier::SystemBackdrop
                } else {
                    BackdropTier::SolidFallback
                },
                dpi_tier: DpiTier::PerMonitorV2,
                native_rounded_corners: true,
                custom_caption_colors: true,
                system_dark_mode_detect: true,
                window_cloaking_api: true,
                global_input_observe: true,
                screen_capture_allowed: true,
            }
        } else if major == 10 {
            Self {
                os,
                backdrop_tier: if dwm_composition {
                    BackdropTier::ThemedOpaque
                } else {
                    BackdropTier::SolidFallback
                },
                dpi_tier: if build >= 15063 {
                    DpiTier::PerMonitorV2
                } else {
                    DpiTier::PerMonitorV1
                },
                native_rounded_corners: false,
                custom_caption_colors: false,
                system_dark_mode_detect: true,
                window_cloaking_api: true,
                global_input_observe: true,
                screen_capture_allowed: true,
            }
        } else if major == 6 && minor >= 2 {
            Self {
                os,
                backdrop_tier: if dwm_composition {
                    BackdropTier::ThemedOpaque
                } else {
                    BackdropTier::SolidFallback
                },
                dpi_tier: if minor >= 3 {
                    DpiTier::PerMonitorV1
                } else {
                    DpiTier::SystemDpi
                },
                native_rounded_corners: false,
                custom_caption_colors: false,
                system_dark_mode_detect: false,
                window_cloaking_api: true,
                global_input_observe: true,
                screen_capture_allowed: true,
            }
        } else {
            Self {
                os,
                backdrop_tier: BackdropTier::SolidFallback,
                dpi_tier: DpiTier::SystemDpi,
                native_rounded_corners: false,
                custom_caption_colors: false,
                system_dark_mode_detect: false,
                window_cloaking_api: false,
                global_input_observe: true,
                screen_capture_allowed: true,
            }
        }
    }

    /// 按 macOS 版本与辅助功能/录屏授权状态推导分级能力（为未来 macOS 后端预留）。
    pub const fn from_macos_version(
        major: u32,
        minor: u32,
        accessibility_granted: bool,
        screen_recording_granted: bool,
    ) -> Self {
        let supports_dark_mode = major > 10 || (major == 10 && minor >= 14);
        Self {
            os: OsFamily::MacOs { major, minor },
            backdrop_tier: BackdropTier::SystemBackdrop,
            dpi_tier: DpiTier::PerMonitorV2,
            native_rounded_corners: true,
            custom_caption_colors: false,
            system_dark_mode_detect: supports_dark_mode,
            window_cloaking_api: false,
            global_input_observe: accessibility_granted,
            screen_capture_allowed: screen_recording_granted,
        }
    }

    /// 是否允许调用扩展客户区框架/非纯色合成路径（`SolidFallback` 下禁止扩展玻璃边框）。
    pub const fn supports_extended_frame(&self) -> bool {
        !matches!(self.backdrop_tier, BackdropTier::SolidFallback)
    }

    /// 是否具备系统级毛玻璃/云母背景材质能力。
    pub const fn supports_system_backdrop(&self) -> bool {
        matches!(self.backdrop_tier, BackdropTier::SystemBackdrop)
    }

    /// 是否支持按显示器独立 DPI 缩放（Per-Monitor V1 或 V2）。
    pub const fn supports_per_monitor_dpi(&self) -> bool {
        !matches!(self.dpi_tier, DpiTier::SystemDpi)
    }

    /// 当前是否为 Windows 平台。
    pub const fn is_windows(&self) -> bool {
        matches!(self.os, OsFamily::Windows { .. })
    }

    /// 当前是否为 macOS 平台。
    pub const fn is_macos(&self) -> bool {
        matches!(self.os, OsFamily::MacOs { .. })
    }

    /// 当前是否为无头平台。
    pub const fn is_headless(&self) -> bool {
        matches!(self.os, OsFamily::Headless)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_disables_all_platform_features() {
        let caps = PlatformCapabilities::headless();
        assert_eq!(caps, PlatformCapabilities::default());
        assert_eq!(caps.os, OsFamily::Headless);
        assert_eq!(caps.backdrop_tier, BackdropTier::SolidFallback);
        assert_eq!(caps.dpi_tier, DpiTier::SystemDpi);
        assert!(!caps.native_rounded_corners);
        assert!(!caps.custom_caption_colors);
        assert!(!caps.system_dark_mode_detect);
        assert!(!caps.window_cloaking_api);
        assert!(!caps.global_input_observe);
        assert!(!caps.screen_capture_allowed);
        assert!(!caps.supports_extended_frame());
        assert!(!caps.supports_system_backdrop());
        assert!(!caps.supports_per_monitor_dpi());
        assert!(caps.is_headless());
        assert!(!caps.is_windows());
        assert!(!caps.is_macos());
    }

    #[test]
    fn windows_11_boundaries_enable_full_tier_with_dwm_guard() {
        for build in [22000, 22621] {
            let caps = PlatformCapabilities::from_windows_version(10, 0, build, true);
            assert_eq!(
                caps.os,
                OsFamily::Windows {
                    major: 10,
                    minor: 0,
                    build,
                }
            );
            assert_eq!(caps.backdrop_tier, BackdropTier::SystemBackdrop);
            assert_eq!(caps.dpi_tier, DpiTier::PerMonitorV2);
            assert!(caps.native_rounded_corners);
            assert!(caps.custom_caption_colors);
            assert!(caps.system_dark_mode_detect);
            assert!(caps.window_cloaking_api);
            assert!(caps.global_input_observe);
            assert!(caps.screen_capture_allowed);
            assert!(caps.supports_extended_frame());
            assert!(caps.supports_system_backdrop());
            assert!(caps.supports_per_monitor_dpi());
            assert!(caps.is_windows());
        }

        let no_dwm = PlatformCapabilities::from_windows_version(10, 0, 22621, false);
        assert_eq!(no_dwm.backdrop_tier, BackdropTier::SolidFallback);
        assert!(!no_dwm.supports_extended_frame());
        assert!(!no_dwm.supports_system_backdrop());
        assert!(no_dwm.native_rounded_corners);
    }

    #[test]
    fn windows_10_distinguishes_1703_dpi_and_dwm_fallback() {
        let pre_1703 = PlatformCapabilities::from_windows_version(10, 0, 14393, true);
        assert_eq!(pre_1703.backdrop_tier, BackdropTier::ThemedOpaque);
        assert_eq!(pre_1703.dpi_tier, DpiTier::PerMonitorV1);
        assert!(!pre_1703.native_rounded_corners);
        assert!(!pre_1703.custom_caption_colors);
        assert!(pre_1703.system_dark_mode_detect);
        assert!(pre_1703.window_cloaking_api);
        assert!(pre_1703.supports_extended_frame());
        assert!(!pre_1703.supports_system_backdrop());
        assert!(pre_1703.supports_per_monitor_dpi());

        let exact_1703 = PlatformCapabilities::from_windows_version(10, 0, 15063, true);
        assert_eq!(exact_1703.dpi_tier, DpiTier::PerMonitorV2);
        assert_eq!(exact_1703.backdrop_tier, BackdropTier::ThemedOpaque);

        let win10_no_dwm = PlatformCapabilities::from_windows_version(10, 0, 19045, false);
        assert_eq!(win10_no_dwm.backdrop_tier, BackdropTier::SolidFallback);
        assert!(!win10_no_dwm.supports_extended_frame());
        assert_eq!(win10_no_dwm.dpi_tier, DpiTier::PerMonitorV2);
    }

    #[test]
    fn windows_8_and_8_1_capabilities() {
        let win81 = PlatformCapabilities::from_windows_version(6, 3, 9600, true);
        assert_eq!(win81.backdrop_tier, BackdropTier::ThemedOpaque);
        assert_eq!(win81.dpi_tier, DpiTier::PerMonitorV1);
        assert!(!win81.native_rounded_corners);
        assert!(!win81.custom_caption_colors);
        assert!(!win81.system_dark_mode_detect);
        assert!(win81.window_cloaking_api);
        assert!(win81.supports_extended_frame());
        assert!(win81.supports_per_monitor_dpi());

        let win81_no_dwm = PlatformCapabilities::from_windows_version(6, 3, 9600, false);
        assert_eq!(win81_no_dwm.backdrop_tier, BackdropTier::SolidFallback);
        assert!(!win81_no_dwm.supports_extended_frame());

        let win80 = PlatformCapabilities::from_windows_version(6, 2, 9200, true);
        assert_eq!(win80.dpi_tier, DpiTier::SystemDpi);
        assert!(!win80.supports_per_monitor_dpi());
        assert!(win80.window_cloaking_api);
    }

    #[test]
    fn windows_7_and_older_always_use_solid_fallback_and_system_dpi() {
        for (major, minor, build, dwm) in [
            (6, 1, 7601, true),
            (6, 1, 7601, false),
            (6, 0, 6002, true),
            (5, 1, 2600, false),
        ] {
            let caps = PlatformCapabilities::from_windows_version(major, minor, build, dwm);
            assert_eq!(caps.backdrop_tier, BackdropTier::SolidFallback);
            assert_eq!(caps.dpi_tier, DpiTier::SystemDpi);
            assert!(!caps.native_rounded_corners);
            assert!(!caps.custom_caption_colors);
            assert!(!caps.system_dark_mode_detect);
            assert!(!caps.window_cloaking_api);
            assert!(caps.global_input_observe);
            assert!(caps.screen_capture_allowed);
            assert!(!caps.supports_extended_frame());
            assert!(!caps.supports_system_backdrop());
            assert!(!caps.supports_per_monitor_dpi());
        }
    }

    #[test]
    fn macos_reflects_permissions_and_dark_mode_version() {
        let restricted = PlatformCapabilities::from_macos_version(14, 5, false, false);
        assert_eq!(
            restricted.os,
            OsFamily::MacOs {
                major: 14,
                minor: 5,
            }
        );
        assert_eq!(restricted.backdrop_tier, BackdropTier::SystemBackdrop);
        assert_eq!(restricted.dpi_tier, DpiTier::PerMonitorV2);
        assert!(restricted.native_rounded_corners);
        assert!(!restricted.custom_caption_colors);
        assert!(restricted.system_dark_mode_detect);
        assert!(!restricted.window_cloaking_api);
        assert!(!restricted.global_input_observe);
        assert!(!restricted.screen_capture_allowed);
        assert!(restricted.supports_extended_frame());
        assert!(restricted.supports_system_backdrop());
        assert!(restricted.supports_per_monitor_dpi());
        assert!(restricted.is_macos());

        let granted = PlatformCapabilities::from_macos_version(15, 0, true, true);
        assert!(granted.global_input_observe);
        assert!(granted.screen_capture_allowed);

        let high_sierra = PlatformCapabilities::from_macos_version(10, 13, true, false);
        assert!(!high_sierra.system_dark_mode_detect);
        let mojave = PlatformCapabilities::from_macos_version(10, 14, false, true);
        assert!(mojave.system_dark_mode_detect);
    }
}

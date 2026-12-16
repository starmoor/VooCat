//! `voocat settings show|set`：查看或修改音量、静音、漫步频率、窗顶地形、开机自启与大模型配置，并通知运行中的实例热重载。

use std::io;

use serde_json::json;
use whisker_core::{
    behavior::WanderFrequency,
    gaze::GazeMode,
    paths::{AppDirs, is_safe_id},
};

use crate::{
    cli::{Opts, usage},
    commands::default_platform,
};

fn parse_bool(flag: &str, raw: &str) -> Result<bool, io::Error> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "1" | "yes" => Ok(true),
        "false" | "off" | "0" | "no" => Ok(false),
        _ => Err(usage(format!("--{flag} 只认 on|off 或 true|false：{raw}"))),
    }
}

pub fn show(_opts: &Opts, json_mode: bool) -> io::Result<i32> {
    let dirs = AppDirs::detect()?;
    let platform = default_platform();
    let app_settings = crate::settings::load(&dirs)?;
    let raw_llm = crate::llm_config::load_raw(&dirs).unwrap_or_default();
    let autostart = platform.autostart_status().unwrap_or(false);
    let has_key = crate::llm_config::has_configured_key(&raw_llm);
    let llm_enabled = raw_llm.enabled.unwrap_or(has_key);

    if json_mode {
        println!(
            "{}",
            json!({
                "ok": true,
                "volume": app_settings.volume,
                "muted": app_settings.muted,
                "effective_volume": app_settings.effective_volume(),
                "wander": app_settings.wander.as_str(),
                "window_terrain": app_settings.window_terrain,
                "do_not_disturb": app_settings.do_not_disturb,
                "gaze_mode": app_settings.gaze_mode.as_str(),
                "shadow_style": app_settings.shadow_style.as_str(),
                "autostart": autostart,
                "llm": {
                    "enabled": llm_enabled,
                    "provider": raw_llm.provider,
                    "model": raw_llm.model,
                    "base_url": raw_llm.base_url,
                    "has_key": has_key,
                }
            })
        );
    } else {
        println!(
            "音量：{}%{}  自主散步：{}  窗顶地形：{}  免打扰：{}  眼神：{}  阴影：{}  开机自启：{}",
            app_settings.volume,
            if app_settings.muted {
                "（静音）"
            } else {
                ""
            },
            app_settings.wander.label(),
            if app_settings.window_terrain {
                "开"
            } else {
                "关"
            },
            if app_settings.do_not_disturb {
                "开"
            } else {
                "关"
            },
            app_settings.gaze_mode.label(),
            app_settings.shadow_style.label(),
            if autostart { "开" } else { "关" }
        );
        println!(
            "大模型：{}  服务商：{}  模型：{}  密钥：{}",
            if llm_enabled { "开" } else { "关" },
            if raw_llm.provider.is_empty() {
                "-"
            } else {
                &raw_llm.provider
            },
            raw_llm.model.as_deref().unwrap_or("默认"),
            if has_key { "已配置" } else { "未配置" }
        );
    }
    Ok(0)
}

pub fn set(opts: &Opts, json_mode: bool) -> io::Result<i32> {
    let instance_id = opts
        .get("id")
        .unwrap_or(crate::commands::control::DEFAULT_ID);
    if !is_safe_id(instance_id) {
        return Err(usage(format!(
            "id 只能含小写字母、数字与连字符：{instance_id}"
        )));
    }
    let dirs = AppDirs::detect()?;
    dirs.ensure()?;
    let platform = default_platform();

    let mut app_settings = crate::settings::load(&dirs)?;
    let mut settings_dirty = false;
    if let Some(raw) = opts.get("volume") {
        let vol: u8 = raw
            .parse()
            .map_err(|_| usage(format!("--volume 必须是 0 到 100 的整数：{raw}")))?;
        if vol > 100 {
            return Err(usage(format!("--volume 必须在 0 到 100 之间：{vol}")));
        }
        app_settings.volume = vol;
        settings_dirty = true;
    }
    if let Some(raw) = opts.get("muted") {
        app_settings.muted = parse_bool("muted", raw)?;
        settings_dirty = true;
    }
    if let Some(raw) = opts.get("wander") {
        app_settings.wander = WanderFrequency::parse(raw)
            .ok_or_else(|| usage(format!("--wander 只认 off|rare|normal：{raw}")))?;
        settings_dirty = true;
    }
    if let Some(raw) = opts.get("window-terrain") {
        app_settings.window_terrain = parse_bool("window-terrain", raw)?;
        settings_dirty = true;
    }
    if let Some(raw) = opts.get("dnd") {
        app_settings.do_not_disturb = parse_bool("dnd", raw)?;
        settings_dirty = true;
    }
    if let Some(raw) = opts.get("gaze-mode") {
        app_settings.gaze_mode = GazeMode::parse(raw)
            .ok_or_else(|| usage(format!("--gaze-mode 只认 action|cursor：{raw}")))?;
        settings_dirty = true;
    }
    if let Some(raw) = opts.get("shadow-style") {
        app_settings.shadow_style = parse_shadow_style(raw)?;
        settings_dirty = true;
    }

    let mut autostart_changed = None;
    if let Some(raw) = opts.get("autostart") {
        autostart_changed = Some(parse_bool("autostart", raw)?);
    }

    let llm_enabled = opts
        .get("llm-enabled")
        .map(|raw| parse_bool("llm-enabled", raw))
        .transpose()?;
    let llm_fields_given = llm_enabled.is_some()
        || opts.get("provider").is_some()
        || opts.get("model").is_some()
        || opts.get("base-url").is_some()
        || opts.get("api-key").is_some();

    if !settings_dirty && autostart_changed.is_none() && !llm_fields_given {
        return Err(usage(
            "至少给一个要改的选项：--volume --muted --wander --window-terrain --dnd --gaze-mode --shadow-style --autostart --llm-enabled --provider --model --base-url --api-key".into(),
        ));
    }

    // 先读出并校验现有 llm.toml，避免损坏配置或无效参数在改写 settings.toml/自启后才失败，或悄悄清空旧 key。
    let llm_draft = if llm_fields_given {
        let mut llm = crate::llm_config::load_raw(&dirs)?;
        if let Some(enabled) = llm_enabled {
            llm.enabled = Some(enabled);
        }
        if let Some(provider) = opts.get("provider") {
            llm.provider = provider.to_string();
        }
        if let Some(model) = opts.get("model") {
            llm.model = Some(model.to_string());
        }
        if let Some(base_url) = opts.get("base-url") {
            llm.base_url = Some(base_url.to_string());
        }
        if let Some(api_key) = opts.get("api-key") {
            llm.api_key = Some(api_key.to_string());
        }
        validate_llm_draft(&llm)?;
        Some(llm)
    } else {
        None
    };

    if settings_dirty {
        crate::settings::save(&dirs, &app_settings)?;
    }
    if let Some(on) = autostart_changed {
        platform.set_autostart(on)?;
    }
    if let Some(llm) = llm_draft {
        crate::llm_config::save(&dirs, &llm, true)?;
    }

    // 尽力通知运行中的实例热重载；实例没跑不算错。
    let notified = if settings_dirty || llm_fields_given {
        matches!(
            crate::commands::control::notify_reload(instance_id, "reload-settings"),
            crate::commands::control::ReloadStatus::Reloaded
        )
    } else {
        false
    };

    if json_mode {
        println!(
            "{}",
            json!({
                "ok": true,
                "volume": app_settings.volume,
                "muted": app_settings.muted,
                "wander": app_settings.wander.as_str(),
                "window_terrain": app_settings.window_terrain,
                "do_not_disturb": app_settings.do_not_disturb,
                "gaze_mode": app_settings.gaze_mode.as_str(),
                "shadow_style": app_settings.shadow_style.as_str(),
                "autostart": autostart_changed.unwrap_or_else(|| platform.autostart_status().unwrap_or(false)),
                "notified": notified,
            })
        );
    } else {
        println!(
            "设置已保存{}",
            if notified {
                format!("，已通知实例 {instance_id} 生效")
            } else {
                String::new()
            }
        );
    }
    Ok(0)
}

/// 在写入 `settings.toml` 或更新自启之前先校验 LLM 配置，避免半截落盘。
fn validate_llm_draft(llm: &crate::llm_config::LlmConfig) -> io::Result<()> {
    let provider = llm.provider.trim().to_ascii_lowercase();
    if !provider.is_empty()
        && !matches!(
            provider.as_str(),
            "glm" | "zhipu" | "bigmodel" | "deepseek" | "custom"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("不认识的服务商 {provider}，可用 deepseek、glm、custom"),
        ));
    }
    if let Some(base) = llm
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        whisker_llm::provider::parse_base_url(base)
            .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    }
    Ok(())
}

fn parse_shadow_style(raw: &str) -> io::Result<crate::settings::ShadowStyleSetting> {
    crate::settings::ShadowStyleSetting::parse(raw)
        .ok_or_else(|| usage(format!("--shadow-style 只认 dark|neutral_halo：{raw}")))
}

#[cfg(test)]
mod tests {
    use super::parse_shadow_style;
    use crate::settings::ShadowStyleSetting;

    #[test]
    fn parse_shadow_style_accepts_known_and_rejects_invalid() {
        assert_eq!(
            parse_shadow_style("dark").unwrap(),
            ShadowStyleSetting::Dark
        );
        assert_eq!(
            parse_shadow_style(" Neutral_Halo ").unwrap(),
            ShadowStyleSetting::NeutralHalo
        );
        let err = parse_shadow_style("glow").unwrap_err();
        assert!(err.to_string().contains("shadow-style"));
        assert!(err.to_string().contains("dark|neutral_halo"));
    }
}

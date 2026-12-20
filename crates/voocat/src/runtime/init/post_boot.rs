//! 启动后装配：应用设置、传感器中枢竞选、mod/档案/提醒/人设/大模型加载与开箱触发。

use super::*;

pub(super) fn finalize_app(
    app: &mut App,
    saved: Option<&crate::profile::Profile>,
    opts_pos: Option<(i32, i32)>,
    headless: bool,
    started: MonoMs,
    sensors: Option<SensorReport>,
    mod_reports: &[whisker_mod::ModReport],
) -> io::Result<()> {
    app.world.note_mono(started);
    app.world.set_wander(app.settings.wander);
    app.world.set_gaze_mode(app.settings.gaze_mode);
    let _ = app.world.set_window_terrain(app.settings.window_terrain);
    app.try_become_hub(false);
    app.note_mod_reports(mod_reports);
    app.apply_mod_look();
    // 感知器没开起来时告诉内核，行为层就知道别指望鼠标。
    app.feed(vec![Event::InputAvailable(
        sensors.map(|report| report.input).unwrap_or(false),
    )])?;
    app.relayout()?;
    let init_hour = (app.local_now().0 / 3600) as u8;
    app.feed(vec![Event::LocalHour { hour: init_hour }])?;
    app.load_saved(saved, opts_pos)?;
    for effect in app.world.set_do_not_disturb(app.settings.do_not_disturb) {
        app.execute(effect)?;
    }
    // 提醒表坏了不该拦住一只猫。记一笔，先不带提醒跑，主人改好文件后 reminder add 会通知重读。
    let reminders_loaded = match app.reload_reminders() {
        Ok(()) => true,
        Err(e) => {
            app.logger
                .warn("run", &format!("先不带提醒运行，提醒表的问题在这里：{e}"));
            false
        }
    };
    // 大模型与记忆都从档案和配置里来。没配大模型时记忆留着，配上就用。
    let persona_path = app.dirs.config_dir().join("persona.toml");
    let (persona, persona_warning) = context::load_persona(&persona_path);
    if let Some(warning) = persona_warning {
        app.logger.warn("run", &warning);
    }
    app.persona = persona.clone();
    let memory = brain::Memory {
        notes: saved.map(|p| p.memory.clone()).unwrap_or_default(),
    };
    match crate::llm_config::choose(&app.dirs) {
        Ok(crate::llm_config::Choice::Ready(llm)) => {
            let described = llm.describe();
            let source = llm.source.clone();
            // 大模型是锦上添花：客户端起不来、线程起不来都不该拦住一只猫。
            let started = spawn_brain(llm.provider, memory.clone(), persona.clone());
            match started {
                Ok(brain) => {
                    app.logger
                        .info("run", &format!("大模型 {described}，配置来自 {source}"));
                    app.brain = Some(brain);
                }
                Err(e) => {
                    app.logger
                        .warn("run", &format!("大模型起不来，先用规则版：{e}"));
                    app.memory_without_brain = memory;
                }
            }
        }
        // 关掉与没配都是正常的，起不来才要人看。
        Ok(crate::llm_config::Choice::Disabled) => {
            app.logger.info("run", "配置里关了大模型，用规则版的心思");
            app.memory_without_brain = memory;
        }
        Ok(crate::llm_config::Choice::Missing) => {
            app.logger.info("run", "没配大模型，用规则版的心思");
            app.memory_without_brain = memory;
        }
        Err(e) => {
            app.logger
                .warn("run", &format!("大模型配置有问题，先用规则版：{e}"));
            if let Some(kind) = crate::llm_fail::CallFailure::from_config_error(&e) {
                let now = app.clock.mono();
                if let Some(line) = app.llm_fail.on_react_failure(kind, now) {
                    app.world.say(line, now, crate::llm_fail::FAILURE_SPEECH_MS);
                }
            }
            app.memory_without_brain = memory;
        }
    }
    // mod 的工具与人设、对话性格倾向以及待触发提醒摘要进脑子。没配大模型时这些步骤什么都不做。
    app.sync_mod_context();
    app.sync_brain_chat_tone();
    if reminders_loaded {
        app.refresh_reminders_summary();
    }
    // 首次运行或上次开箱没走完时进入开箱状态机（headless 跳过，测试可通过 sim-onboard 显式进入）。
    if !headless {
        let progress = crate::onboard::Progress::load(&app.dirs);
        if !progress.done {
            let act = if !progress.calmed {
                whisker_core::onboard::OnboardAct::Package
            } else if !progress.named {
                whisker_core::onboard::OnboardAct::Nameplate
            } else if !progress.called {
                whisker_core::onboard::OnboardAct::Call
            } else {
                whisker_core::onboard::OnboardAct::Settle
            };
            app.feed(vec![Event::OnboardStart {
                act,
                replay: false,
                name: app.persona.name.clone(),
                now: app.clock.mono(),
            }])?;
            app.sync_onboard_ui();
        }
    }
    Ok(())
}

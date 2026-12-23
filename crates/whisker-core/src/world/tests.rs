//! World：内核状态机的单元测试入口。
//! 子模块导航：窗口多屏/拖拽/朝向核心 `window_core`、头部与气泡道具 `speech_and_props`，及各专项测试子模块。

use super::*;

#[cfg(test)]
mod action;
#[cfg(test)]
mod action_flavor;
#[cfg(test)]
mod audit_pedometer_timer;
#[cfg(test)]
mod batch78_gates;
#[cfg(test)]
mod batch79_celebration;
#[cfg(test)]
mod batch80_integration;
#[cfg(test)]
mod batch81_mood_spark;
#[cfg(test)]
mod batch82_five_cues;
#[cfg(test)]
mod batch83_wind_down_visual;
#[cfg(test)]
mod batch84_visual_gates;
#[cfg(test)]
mod batch85_rest_cue;
#[cfg(test)]
mod batch86_all_cues;
#[cfg(test)]
mod batch87_morning_cue;
#[cfg(test)]
mod batch88_eight_cues;
#[cfg(test)]
mod batch90_attributes_and_physique;
#[cfg(test)]
mod batch91_rig_physique_and_affect;
#[cfg(test)]
mod breathing;
#[cfg(test)]
mod circadian;
#[cfg(test)]
mod cross_feature_audit;
#[cfg(test)]
mod debug_edit;
#[cfg(test)]
mod emergence;
#[cfg(test)]
mod engagement;
#[cfg(test)]
mod expression;
#[cfg(test)]
mod fuzz;
#[cfg(test)]
mod gaze;
#[cfg(test)]
mod jump_route;
#[cfg(test)]
mod laser;
#[cfg(test)]
mod milestone_easter_egg;
#[cfg(test)]
mod mind;
#[cfg(test)]
mod night_owl;
#[cfg(test)]
mod pawprints_and_nest;
#[cfg(test)]
mod pedometer_and_timer;
#[cfg(test)]
mod peek_box;
#[cfg(test)]
mod peer_skit;
#[cfg(test)]
mod perception;
#[cfg(test)]
mod petting_and_weather;
#[cfg(test)]
mod plant;
#[cfg(test)]
mod pomodoro;
#[cfg(test)]
mod ragdoll;
#[cfg(test)]
mod screen_edge_peek;
#[cfg(test)]
mod sound;
#[cfg(test)]
mod speech_and_props;
#[cfg(test)]
mod sunbath_and_milestones;
#[cfg(test)]
mod terrain_jump;
#[cfg(test)]
mod terrain_jump_edge;
#[cfg(test)]
mod terrain_review;
#[cfg(test)]
mod treat_and_care;
#[cfg(test)]
mod water_bowl_and_todo;
#[cfg(test)]
mod window_core;
#[cfg(test)]
mod window_obstacle;
#[cfg(test)]
mod window_pass;
#[cfg(test)]
mod window_pass_dead_end;
#[cfg(test)]
mod yarn_and_social;

//! 宠物的互动动作枚举、菜单标签映射与单次/批量数值增量应用。

use super::{Stat, Stats};

/// 一次动作带来的即时变化。喂食、喝水、玩耍都用它。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Delta {
    pub stat: Stat,
    pub amount: f32,
}

/// 用户或行为层能对宠物做的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Eat,
    Drink,
    Play,
    Snack,
    Pet,
    /// 猫自己伸个懒腰，提醒主人起来走走时用。
    Stretch,
}

impl Stats {
    /// 套用一次动作。喂食在很饿时增重少，不饿还喂就长胖；玩耍与伸懒腰锻炼肌肉量。
    pub fn apply(&mut self, action: Action) {
        match action {
            Action::Eat => {
                let was_hungry = self.get(Stat::Hunger);
                self.set(Stat::Hunger, was_hungry - 45.0);
                let gain = if was_hungry < 20.0 { 5.0 } else { 1.5 };
                self.set(Stat::Weight, self.get(Stat::Weight) + gain);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 6.0);
                let health_delta = if was_hungry < 20.0 { -0.5 } else { 1.5 };
                self.set(Stat::Health, self.get(Stat::Health) + health_delta);
            }
            Action::Drink => {
                self.set(Stat::Thirst, self.get(Stat::Thirst) - 55.0);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 2.0);
                self.set(Stat::Health, self.get(Stat::Health) + 1.0);
            }
            Action::Play => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 18.0);
                self.set(Stat::Fatigue, self.get(Stat::Fatigue) + 9.0);
                self.set(Stat::Hunger, self.get(Stat::Hunger) + 6.0);
                self.set(Stat::Thirst, self.get(Stat::Thirst) + 7.0);
                self.set(Stat::Weight, self.get(Stat::Weight) - 1.0);
                self.set(Stat::Muscle, self.get(Stat::Muscle) + 2.5);
                self.set(Stat::Health, self.get(Stat::Health) + 1.2);
            }
            Action::Snack => {
                self.set(Stat::Hunger, self.get(Stat::Hunger) - 12.0);
                self.set(Stat::Weight, self.get(Stat::Weight) + 2.5);
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 10.0);
                self.set(Stat::Health, self.get(Stat::Health) - 0.5);
            }
            Action::Pet => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 5.0);
                self.set(Stat::Health, self.get(Stat::Health) + 0.4);
            }
            // 伸懒腰解一点乏，也开心一点、顺手舒展肌肉。
            Action::Stretch => {
                self.set(Stat::Happiness, self.get(Stat::Happiness) + 4.0);
                self.set(Stat::Fatigue, self.get(Stat::Fatigue) - 5.0);
                self.set(Stat::Muscle, self.get(Stat::Muscle) + 0.8);
                self.set(Stat::Health, self.get(Stat::Health) + 0.6);
            }
        }
    }

    /// 多套一组通用增量，留给 mod 定义的动作；非有限增量静默忽略，防止污染原值。
    pub fn apply_deltas(&mut self, deltas: &[Delta]) {
        for d in deltas {
            if d.amount.is_finite() {
                self.set(d.stat, self.get(d.stat) + d.amount);
            }
        }
    }
}

impl Action {
    /// 右键菜单里显示的名字。
    pub fn label(self) -> &'static str {
        match self {
            Action::Eat => "喂食",
            Action::Drink => "喂水",
            Action::Play => "玩一会儿",
            Action::Snack => "给零食",
            Action::Pet => "摸摸头",
            Action::Stretch => "伸懒腰",
        }
    }

    /// 从菜单下标换回动作。顺序与 `label` 的列举顺序无关，调用方自己维护表。
    pub fn from_label(label: &str) -> Option<Action> {
        [
            Action::Eat,
            Action::Drink,
            Action::Play,
            Action::Snack,
            Action::Pet,
        ]
        .into_iter()
        .find(|a| a.label() == label)
    }
}

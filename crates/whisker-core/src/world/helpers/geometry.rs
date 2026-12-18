//! 窗口所在屏幕区域选择、矩形重叠面积、气泡文案裁剪与相关辅助单元测试。

use super::*;

/// 挑窗口该算在哪块屏上：中心落在哪块就用哪块。
/// 落在屏与屏之间的缝里时，先看横坐标落在哪块屏的范围内，再看纵坐标。各屏高度不同时，
/// 从高屏往矮屏拖，窗口会先停在矮屏下沿以外，按横坐标认屏，猫才会被夹上矮屏而不是贴在高屏边上不动。
/// 都不落时取与窗口重叠面积最大的那块。
pub(in crate::world) fn pick_area_idx(areas: &[Rect], window: Rect) -> usize {
    let center = window.center();
    areas
        .iter()
        .position(|area| area.contains(center))
        .or_else(|| {
            areas
                .iter()
                .position(|area| center.x >= area.x && center.x < area.right())
        })
        .or_else(|| {
            areas
                .iter()
                .position(|area| center.y >= area.y && center.y < area.bottom())
        })
        .or_else(|| {
            areas
                .iter()
                .enumerate()
                .max_by_key(|(_, area)| overlap(**area, window))
                .map(|(idx, _)| idx)
        })
        .unwrap_or(0)
}

pub(in crate::world) fn pick_area(areas: &[Rect], window: Rect) -> Option<Rect> {
    if areas.is_empty() {
        None
    } else {
        areas.get(pick_area_idx(areas, window)).copied()
    }
}

/// 两个矩形的重叠面积，不相交是 0。
pub(in crate::world) fn overlap(a: Rect, b: Rect) -> i64 {
    let w = i64::from(a.right().min(b.right())) - i64::from(a.x.max(b.x));
    let h = i64::from(a.bottom().min(b.bottom())) - i64::from(a.y.max(b.y));
    if w > 0 && h > 0 { w * h } else { 0 }
}

/// 把一句话修进气泡：超过 [`MAX_SPEECH_CHARS`] 的截掉，留个省略号。按字数算，不按字节。
/// 运行时比较大模型的话与规则版的那句是不是同一句时也用它，比的是屏幕上看得到的那一句。
pub fn fit_speech(text: &str) -> String {
    let mut indices = text.char_indices();
    if let Some((cut, _)) = indices.nth(MAX_SPEECH_CHARS - 1)
        && indices.next().is_some()
    {
        let mut kept = String::with_capacity(cut + '…'.len_utf8());
        kept.push_str(&text[..cut]);
        kept.push('…');
        kept
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod helper_tests {
    use super::*;

    #[test]
    fn overlap_handles_extreme_disjoint_rects() {
        let a = Rect::new(i32::MIN, i32::MIN, 10, 10);
        let b = Rect::new(i32::MAX - 10, i32::MAX - 10, 10, 10);
        assert_eq!(overlap(a, b), 0);
    }

    #[test]
    fn onboard_note_meta_syncs_world_and_skips_replay() {
        use crate::{
            onboard::{OnboardAct, OnboardInput},
            stats::{Breed, MAX_AGE_MONTHS, age_from_seed},
        };
        let work = Rect::new(0, 0, 1920, 1040);
        let mut world = World::new(Point::new(100, 100), Point::new(192, 288), work, 1);
        world.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: false,
            name: String::new(),
            now: MonoMs(0),
        });
        world.handle(Event::OnboardInput {
            input: OnboardInput::SetNoteMeta {
                breed: Breed::Ragdoll,
                age_months: 999.0,
            },
        });
        assert_eq!(world.breed(), Breed::Ragdoll);
        assert_eq!(world.age_months(), MAX_AGE_MONTHS);

        world.handle(Event::OnboardInput {
            input: OnboardInput::ShuffleNote { seed: 7 },
        });
        let expected_breed = Breed::from_seed(7);
        let expected_age = age_from_seed(7);
        assert_eq!(world.breed(), expected_breed);
        assert_eq!(world.age_months(), expected_age);

        // 重播模式下修改便签不得覆盖 World 既有品种与月龄。
        world.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: String::new(),
            now: MonoMs(100),
        });
        world.handle(Event::OnboardInput {
            input: OnboardInput::SetNoteMeta {
                breed: Breed::Siamese,
                age_months: 6.0,
            },
        });
        world.handle(Event::OnboardInput {
            input: OnboardInput::ShuffleNote { seed: 99 },
        });
        assert_eq!(world.breed(), expected_breed);
        assert_eq!(world.age_months(), expected_age);
    }
}

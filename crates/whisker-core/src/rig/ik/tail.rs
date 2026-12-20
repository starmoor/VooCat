//! 尾巴三次贝塞尔控制点（站/坐/卧/窜/垂悬）的几何构建。

use super::{BodyMode, Pose, dart_intensity_of, lerp2, rotate_pt};

pub(in crate::rig) fn build_tail(
    p: &Pose,
    squash_pt: impl Fn([f32; 2]) -> [f32; 2],
) -> [[f32; 2]; 4] {
    let wag = p.tail_wag.to_radians().sin();
    let spine_back = -46.0 * 0.45 * p.spine_stretch * 0.56;
    let (root, c1, c2, tip) = match p.mode {
        BodyMode::Stand => (
            [54.0 + spine_back, 105.5],
            [28.0 + spine_back, 107.5],
            [12.0 + spine_back, 83.5 - wag * 4.5],
            [28.0 + spine_back, 57.5 - wag * 7.5],
        ),
        BodyMode::Sit => {
            let ant = p.hind_antenna;
            let happy_upright = p.emotion == crate::pose::Emotion::Happy
                && p.tail_lift >= 15.0
                && ant < 0.05
                && p.prop != crate::pose::Prop::PeekBox;
            if happy_upright {
                (
                    [74.0 + spine_back * 0.6, 128.0],
                    [44.0 + spine_back * 0.6, 114.0],
                    [36.0 + spine_back * 0.6 - wag * 4.5, 68.0],
                    [50.0 + spine_back * 0.6 + wag * 7.5, 42.0 + wag.abs() * 3.0],
                )
            } else {
                let rest = (
                    [78.0 + spine_back * 0.6, 136.0],
                    [42.0 + spine_back * 0.6, 144.0 + wag],
                    [148.0 + wag * 3.0, 147.0],
                    [168.0 + wag * 4.0, 138.0],
                );
                let groom = (
                    [72.0 + spine_back * 0.6, 138.0],
                    [48.0 + spine_back * 0.6, 144.0 + wag],
                    [26.0 + spine_back * 0.6, 145.5 + wag],
                    [10.0, 140.0 + wag * 2.0],
                );
                (
                    lerp2(rest.0, groom.0, ant),
                    lerp2(rest.1, groom.1, ant),
                    lerp2(rest.2, groom.2, ant),
                    lerp2(rest.3, groom.3, ant),
                )
            }
        }
        BodyMode::Lie => (
            [50.0 + spine_back * 0.6, 130.0],
            [20.0 + spine_back * 0.6, 138.0],
            [70.0, 143.0 + wag],
            [130.0, 145.0 + wag * 2.0],
        ),
    };
    let happy_sit_tail = p.mode == BodyMode::Sit
        && p.emotion == crate::pose::Emotion::Happy
        && p.tail_lift >= 15.0
        && p.hind_antenna < 0.05
        && p.prop != crate::pose::Prop::PeekBox;
    let tail_rot = if happy_sit_tail {
        (p.tail_lift - 18.0) * 0.45
    } else {
        p.tail_lift
    };
    let raw_root = root;
    let mut root = squash_pt(raw_root);
    let tail_dx = root[0] - raw_root[0];
    let place = |pt: [f32; 2]| {
        rotate_pt(
            [pt[0] + tail_dx, squash_pt(pt)[1]],
            (root[0], root[1]),
            tail_rot,
        )
    };
    let mut c1 = place(c1);
    let mut c2 = place(c2);
    let mut tip = place(tip);

    // 高拉长「窜（Dart）」区间：尾巴水平拉直拖在身后（钳制左边界防止出画布）。
    let dart = dart_intensity_of(p.spine_stretch, p.limb_stretch);
    if dart > 0.01 && p.dangle <= 0.15 {
        c1 = lerp2(c1, [(root[0] - 15.0).max(16.0), root[1] - 1.5], dart);
        c2 = lerp2(
            c2,
            [(root[0] - 29.0).max(11.0), root[1] - 2.5 + wag * 1.5],
            dart,
        );
        tip = lerp2(
            tip,
            [(root[0] - 41.0).max(8.0), root[1] - 1.0 + wag * 2.5],
            dart,
        );
    }

    // 被拎起悬空时尾巴放松下垂
    if p.dangle > 0.0 {
        let d = p.dangle;
        root = lerp2(root, [64.0, 126.0], d);
        c1 = lerp2(c1, [48.0, 144.0], d);
        c2 = lerp2(c2, [42.0, 162.0], d);
        tip = lerp2(tip, [52.0, 174.0], d);
    }

    [root, c1, c2, tip]
}

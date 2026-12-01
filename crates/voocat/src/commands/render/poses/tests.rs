//! `voocat render --pose` 命名姿态表单元测试：核心采样器对齐与表情通道符号校验。

use whisker_core::pose::Emotion;

use super::*;

fn assert_close(a: f32, b: f32, label: &str) {
    assert!((a - b).abs() < 1e-3, "{label}: {a} != {b}");
}

#[test]
fn named_poses_match_core_sampler_key_fields() {
    let held = named_pose("held", None).unwrap();
    let core_held = sample_preview_pose(
        Behavior::Held,
        ActionPayload::Held { struggled: false },
        0.0,
        0.0,
        5000,
        None,
    );
    assert_close(held.dangle, core_held.dangle, "held.dangle");
    assert_close(held.body_squash, core_held.body_squash, "held.body_squash");

    let struggle = named_pose("struggle", None).unwrap();
    let core_struggle = sample_preview_pose(
        Behavior::Held,
        ActionPayload::Held { struggled: true },
        0.0,
        0.0,
        5000,
        Some((MicroId::ScruffStruggle, 300)),
    );
    assert_close(struggle.dangle, core_struggle.dangle, "struggle.dangle");
    for i in 0..4 {
        assert_close(
            struggle.leg_lift[i],
            core_struggle.leg_lift[i],
            "struggle.leg_lift",
        );
    }

    let groom = named_pose("groom", None).unwrap();
    let core_groom = sample_preview_pose(
        Behavior::Groom,
        ActionPayload::Groom {
            style: GroomStyle::FacePaw,
        },
        0.50,
        0.0,
        5000,
        None,
    );
    assert_close(groom.tongue_out, core_groom.tongue_out, "groom.tongue_out");

    let hind = named_pose("groom-hind", None).unwrap();
    let core_hind = sample_preview_pose(
        Behavior::Groom,
        ActionPayload::Groom {
            style: GroomStyle::HindLeg,
        },
        1.0,
        0.0,
        5000,
        None,
    );
    assert_close(
        hind.hind_antenna,
        core_hind.hind_antenna,
        "groom-hind.hind_antenna",
    );

    let dizzy = named_pose("dizzy", None).unwrap();
    let core_dizzy = sample_preview_dizzy(0.95);
    assert_close(dizzy.dizzy, core_dizzy.dizzy, "dizzy.dizzy");
    assert_close(
        dizzy.dizzy_phase,
        core_dizzy.dizzy_phase,
        "dizzy.dizzy_phase",
    );

    for (name, variant) in [
        ("stretch-bow", PoseVariant::StretchBow),
        ("sleep-loaf", PoseVariant::SleepLoaf),
        ("yawn-big", PoseVariant::YawnBig),
        ("pet-nuzzle", PoseVariant::PetNuzzle),
        ("knead-bliss", PoseVariant::KneadBliss),
        ("watch-crouch", PoseVariant::WatchCrouch),
        ("greet-blink", PoseVariant::GreetBlink),
        ("type-sleepy", PoseVariant::TypeSleepy),
        ("held-long", PoseVariant::HeldLong),
    ] {
        let got = named_pose(name, None).unwrap();
        let want = sample_pose_variant(variant, variant.default_preview_t());
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn expression_preview_presets_have_expected_signed_channels() {
    let glare = named_pose("expr-glare", None).unwrap();
    assert!(glare.brow_press > 0.4 && glare.brow_tilt > 0.5);
    let pout = named_pose("expr-pout", None).unwrap();
    assert!(pout.brow_press > 0.1 && pout.brow_tilt < -0.5);
    let curious = named_pose("expr-curious", None).unwrap();
    assert!(curious.brow_press < -0.3);
    let squint = named_pose("expr-squint", None).unwrap();
    assert!(squint.lower_lid > 0.4 && squint.emotion == Emotion::Happy);
}

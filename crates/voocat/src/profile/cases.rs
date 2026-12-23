//! 实例档案的读写 round-trip、损坏保留、记忆清洗与 v1 性格升级单元测试。

use super::*;
use whisker_core::stats::DEFAULT_AGE_MONTHS;

fn temp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("voocat-profile-{tag}-{}.json", std::process::id()))
}

fn snapshot() -> Snapshot {
    Snapshot {
        pos: Point::new(10, 20),
        nest: Point::new(5, 6),
        needs: Needs {
            hunger: 31.0,
            thirst: 25.0,
            fatigue: 12.5,
            weight: 33.0,
            happiness: 80.0,
            health: 88.5,
            muscle: 42.0,
        },
        personality: Personality {
            temperament: 62.0,
            affectionate: 65.5,
            curious: 54.0,
            boldness: 71.5,
        },
        age_months: 18.0,
        breed: Breed::Calico,
        sex: Sex::Female,
        metabolic_state: MetabolicState::Neutered,
        taste_profile: TasteProfile::from_seed(77),
        trust: 62.5,
        peak_trust: 70.0,
        play_habits: PlayHabits {
            yarn_ball: 1.25,
            peek_box: 0.92,
            sunbath: 1.10,
            cozy_nest: 1.05,
            scratch_break: 0.88,
        },
        owner_peak_hour_offset: 1.25,
        marks: (Some(UnixMs(123)), Some(LocalDay(20_261_215))),
    }
}

#[test]
fn round_trip_through_file() {
    let path = temp_path("roundtrip");
    assert!(load(&path).unwrap().is_none());
    let profile = Profile::from_snapshot(&snapshot(), UnixMs(9_999));
    save(&path, &profile).unwrap();
    let back = load(&path).unwrap().unwrap();
    assert_eq!(back, profile);
    assert_eq!(
        back.to_snapshot(Personality::default(), DEFAULT_AGE_MONTHS, Breed::default()),
        snapshot()
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn broken_file_is_an_error_not_silence() {
    let path = temp_path("broken");
    std::fs::write(&path, "{ not json").unwrap();
    let err = load(&path).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn newer_file_keeps_the_known_fields() {
    let path = temp_path("newer");
    std::fs::write(
        &path,
        r#"{"version":99,"saved_at":5,"pos":[1,2],"nest":[3,4],"needs":[1.5,2.5,3.5,4.5,5.5],"water_mark":null,"morning_done":null,"mood":"ok"}"#,
    )
    .unwrap();
    let profile = load(&path).unwrap().unwrap();
    assert_eq!(profile.version, 99);
    assert_eq!(profile.pos, (1, 2));
    assert_eq!(profile.needs, [1.5, 2.5, 3.5, 4.5, 5.5]);
    assert_eq!(profile.health, Needs::default().health);
    assert_eq!(profile.muscle, Needs::default().muscle);
    assert_eq!(profile.personality, None);
    let fallback_p = Personality::from_seed(42);
    let fallback_taste = TasteProfile::from_seed(42);
    let snap = profile.to_snapshot_with_bio(
        fallback_p,
        24.0,
        Breed::Ragdoll,
        Sex::Female,
        MetabolicState::Intact,
        &fallback_taste,
    );
    assert_eq!(snap.personality, fallback_p);
    assert_eq!(snap.age_months, 24.0);
    assert_eq!(snap.breed, Breed::Ragdoll);
    assert_eq!(snap.sex, Sex::Female);
    assert_eq!(snap.metabolic_state, MetabolicState::Intact);
    assert_eq!(snap.taste_profile, fallback_taste);
    std::fs::write(&path, r#"{"version":99,"saved_at":5}"#).unwrap();
    assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn odd_floats_survive_the_file() {
    let path = temp_path("floats");
    let mut snap = snapshot();
    snap.needs = Needs {
        hunger: 0.1,
        thirst: 33.333_33,
        fatigue: 99.609_375,
        weight: 12.5,
        happiness: 70.7,
        health: 84.125,
        muscle: 36.25,
    };
    let profile = Profile::from_snapshot(&snap, UnixMs(9_999));
    save(&path, &profile).unwrap();
    let back = load(&path).unwrap().unwrap();
    assert_eq!(back, profile);
    assert_eq!(
        back.to_snapshot(Personality::default(), DEFAULT_AGE_MONTHS, Breed::default()),
        snap
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn memory_sanitization_drops_blank_duplicates_and_overflow() {
    let cleaned = sanitize_memory(vec![
        "   ".into(),
        "喜欢喝温水".into(),
        "喜欢喝温水".into(),
        "a".repeat(MAX_NOTE_CHARS + 5),
    ]);
    assert_eq!(cleaned, vec!["喜欢喝温水".to_string()]);
}

#[test]
fn v1_four_element_personality_upgrades_and_invalid_lengths_fail() {
    let path = temp_path("v1_upgrade");
    let v1 = r#"{"version":1,"saved_at":123,"pos":[10,20],"nest":[30,40],"needs":[10,20,30,40,50],"personality":[80.0,65.0,70.0,20.0],"water_mark":null,"morning_done":null,"memory":["喜欢晒太阳"]}"#;
    std::fs::write(&path, v1).unwrap();
    let profile = load(&path).unwrap().unwrap();
    assert_eq!(profile.personality, Some([80.0, 65.0, 70.0]));
    assert_eq!(profile.memory, vec!["喜欢晒太阳".to_string()]);

    let bad_len = r#"{"version":1,"saved_at":123,"pos":[10,20],"nest":[30,40],"needs":[10,20,30,40,50],"personality":[80.0,65.0],"water_mark":null,"morning_done":null}"#;
    std::fs::write(&path, bad_len).unwrap();
    assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);

    let bad_type = r#"{"version":1,"saved_at":123,"pos":[10,20],"nest":[30,40],"needs":[10,20,30,40,50],"personality":[80.0,null,70.0],"water_mark":null,"morning_done":null}"#;
    std::fs::write(&path, bad_type).unwrap();
    assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn legacy_profile_without_bio_fields_backfills_losslessly_from_seed() {
    let path = temp_path("legacy_bio");
    let legacy = r#"{"version":2,"saved_at":456,"pos":[10,20],"nest":[30,40],"needs":[20,30,15,40,75],"personality":[61.0,68.0,52.0],"age_months":14.0,"breed":"orange_tabby","water_mark":null,"morning_done":null}"#;
    std::fs::write(&path, legacy).unwrap();
    let profile = load(&path).unwrap().unwrap();
    assert_eq!(profile.boldness, None);
    assert_eq!(profile.sex, None);
    assert_eq!(profile.metabolic_state, None);
    assert_eq!(profile.taste_profile, None);

    let seed = 2026_1224;
    let fb_p = Personality::from_seed(seed);
    let fb_sex = Sex::from_seed(seed);
    let fb_taste = TasteProfile::from_seed(seed);
    let snap = profile.to_snapshot_with_bio(
        fb_p,
        12.0,
        Breed::from_seed(seed),
        fb_sex,
        MetabolicState::Intact,
        &fb_taste,
    );
    assert_eq!(snap.personality.temperament, 61.0);
    assert_eq!(snap.personality.affectionate, 68.0);
    assert_eq!(snap.personality.curious, 52.0);
    assert_eq!(snap.personality.boldness, fb_p.boldness);
    assert_eq!(snap.breed, Breed::OrangeTabby);
    assert_eq!(snap.sex, fb_sex);
    assert_eq!(snap.metabolic_state, MetabolicState::Intact);
    assert_eq!(snap.taste_profile, fb_taste);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn dirty_profile_values_and_cat_profile_metabolism_zero_are_sanitized() {
    use whisker_core::stats::{CatProfile, GENE_METABOLISM_MIN, Genes, TASTE_MAX, TASTE_MIN};

    let mut dirty_taste = BTreeMap::new();
    dirty_taste.insert("meal".to_string(), 9.9);
    dirty_taste.insert("water".to_string(), 0.01);
    dirty_taste.insert("treat_fish".to_string(), f32::NAN);
    dirty_taste.insert("   ".to_string(), 1.1);

    let mut dirty = Profile {
        version: VERSION,
        saved_at: 1,
        pos: (0, 0),
        nest: (0, 0),
        needs: [f32::NAN, f32::INFINITY, -20.0, 150.0, f32::NEG_INFINITY],
        health: f32::NAN,
        muscle: 999.0,
        personality: Some([120.0, -5.0, 50.0]),
        boldness: Some(f32::INFINITY),
        age_months: Some(f32::NAN),
        breed: Some("unknown_breed".into()),
        sex: Some("unknown_sex".into()),
        metabolic_state: Some("invalid_state".into()),
        taste_profile: Some(dirty_taste),
        trust: None,
        peak_trust: None,
        play_habits: None,
        owner_peak_hour_offset: None,
        water_mark: None,
        morning_done: None,
        memory: vec!["   ".into(), "有效记忆".into()],
    };
    dirty.sanitize();
    assert_eq!(dirty.needs, [50.0, 50.0, 0.0, 100.0, 50.0]);
    assert_eq!(dirty.health, Needs::default().health);
    assert_eq!(dirty.muscle, 100.0);
    assert_eq!(dirty.personality, Some([100.0, 0.0, 50.0]));
    assert_eq!(dirty.boldness, None);
    assert_eq!(dirty.age_months, Some(DEFAULT_AGE_MONTHS));
    assert_eq!(dirty.memory, vec!["有效记忆".to_string()]);

    let fb_p = Personality::from_seed(99);
    let fb_taste = TasteProfile::from_seed(99);
    let snap = dirty.to_snapshot_with_bio(
        fb_p,
        DEFAULT_AGE_MONTHS,
        Breed::Siamese,
        Sex::Female,
        MetabolicState::Neutered,
        &fb_taste,
    );
    assert_eq!(snap.personality.boldness, fb_p.boldness);
    assert_eq!(snap.breed, Breed::Siamese);
    assert_eq!(snap.sex, Sex::Female);
    assert_eq!(snap.metabolic_state, MetabolicState::Neutered);
    assert_eq!(snap.taste_profile.factor("meal"), TASTE_MAX);
    assert_eq!(snap.taste_profile.factor("water"), TASTE_MIN);
    assert_eq!(snap.taste_profile.factor("treat_fish"), 1.0);
    assert_eq!(
        snap.taste_profile.factor("treat_tube"),
        fb_taste.factor("treat_tube")
    );
    assert!(!snap.taste_profile.0.contains_key("   "));

    let mut bio = CatProfile {
        genes: Genes {
            metabolism: 0.0,
            appetite: f32::NAN,
            energy: f32::INFINITY,
            ..Genes::default()
        },
        age_months: f32::NEG_INFINITY,
        ..CatProfile::default()
    };
    bio.sanitize();
    assert_eq!(bio.genes.metabolism, GENE_METABOLISM_MIN);
    assert_eq!(bio.genes.appetite, 1.0);
    assert_eq!(bio.genes.energy, 1.0);
    assert_eq!(bio.age_months, DEFAULT_AGE_MONTHS);
    assert!(bio.bmr_multiplier().is_finite() && bio.bmr_multiplier() > 0.0);
}

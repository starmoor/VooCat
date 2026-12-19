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
        },
        age_months: 18.0,
        breed: Breed::Calico,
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
    let snap = profile.to_snapshot(fallback_p, 24.0, Breed::Ragdoll);
    assert_eq!(snap.personality, fallback_p);
    assert_eq!(snap.age_months, 24.0);
    assert_eq!(snap.breed, Breed::Ragdoll);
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

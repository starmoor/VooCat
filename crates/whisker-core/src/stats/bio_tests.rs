//! 生物基线专项单元测试：覆盖品种偏置、性别与代谢稳态、四维性格、基因分布、食物营养画像与档案清洗。

use super::*;

#[test]
fn breed_bias_table_stays_in_bounds_and_roundtrips() {
    for breed in BREEDS {
        let bias = breed.bias();
        assert!((0.90..=1.15).contains(&bias.frame_scale), "{breed:?}");
        assert!((0.94..=1.06).contains(&bias.bmr_bias), "{breed:?}");
        assert!((-5.0..=6.0).contains(&bias.temperament), "{breed:?}");
        assert!((-2.0..=6.0).contains(&bias.affectionate), "{breed:?}");
        assert!((-2.0..=5.0).contains(&bias.curious), "{breed:?}");
        assert!((-4.0..=6.0).contains(&bias.boldness), "{breed:?}");
        assert_eq!(breed.frame_scale(), bias.frame_scale);
        assert_eq!(breed.bmr_bias(), bias.bmr_bias);
        assert_eq!(Breed::parse(breed.as_str()), Some(breed));
        assert_eq!(Breed::parse(breed.label()), Some(breed));
        assert_eq!(Breed::parse(breed.short_label()), Some(breed));
    }
    assert_eq!(Breed::parse("no_such_breed"), None);
}

#[test]
fn sex_and_metabolic_state_constants_parse_and_seed_balance() {
    for sex in SEXES {
        assert_eq!(Sex::parse(sex.as_str()), Some(sex));
        assert_eq!(Sex::parse(sex.label()), Some(sex));
    }
    assert_eq!(Sex::parse("unknown"), None);
    assert!(Sex::Male.sex_frame() > Sex::Female.sex_frame());
    assert!(Sex::Male.sex_bmr() > Sex::Female.sex_bmr());
    assert!(Sex::Female.softness_offset() > Sex::Male.softness_offset());

    let mut males = 0usize;
    let mut females = 0usize;
    for seed in 0u64..200 {
        let s = Sex::from_seed(seed);
        assert_eq!(s, Sex::from_seed(seed));
        match s {
            Sex::Male => males += 1,
            Sex::Female => females += 1,
        }
    }
    assert!(
        males >= 60 && females >= 60,
        "性别种子分布应接近均衡: males={males} females={females}"
    );

    assert_eq!(
        MetabolicState::parse("intact"),
        Some(MetabolicState::Intact)
    );
    assert_eq!(
        MetabolicState::parse("NEUTERED"),
        Some(MetabolicState::Neutered)
    );
    assert_eq!(
        MetabolicState::parse(MetabolicState::Intact.label()),
        Some(MetabolicState::Intact)
    );
    assert_eq!(
        MetabolicState::parse(MetabolicState::Neutered.label()),
        Some(MetabolicState::Neutered)
    );
    assert_eq!(MetabolicState::parse("other"), None);
    assert!((MetabolicState::Intact.bmr_mult() - 1.0).abs() < 1e-6);
    assert!((MetabolicState::Neutered.bmr_mult() - 0.82).abs() < 1e-6);
    assert!((MetabolicState::Neutered.appetite_mult() - 1.12).abs() < 1e-6);
    assert!(MetabolicState::Neutered.softness_offset() > MetabolicState::Intact.softness_offset());
}

#[test]
fn personality_4d_supports_boldness_breed_bias_and_sanitize() {
    let def = Personality::default();
    assert_eq!(def.boldness, DEFAULT_BOLDNESS);

    let seed = 2026_0301;
    let cow = Personality::from_seed_for_breed(seed, Breed::CowCat);
    let ragdoll = Personality::from_seed_for_breed(seed, Breed::Ragdoll);
    assert_eq!(cow, Personality::from_seed_for_breed(seed, Breed::CowCat));
    assert!(
        cow.temperament > ragdoll.temperament,
        "奶牛猫先天底色应高于布偶猫: {cow:?} vs {ragdoll:?}"
    );
    assert!(
        cow.boldness > ragdoll.boldness,
        "奶牛猫胆量偏置应高于布偶猫: {cow:?} vs {ragdoll:?}"
    );
    assert!(
        ragdoll.affectionate > cow.affectionate,
        "布偶猫粘人偏置应高于奶牛猫: {cow:?} vs {ragdoll:?}"
    );
    for v in [cow.temperament, cow.affectionate, cow.curious, cow.boldness] {
        assert!((0.0..=100.0).contains(&v));
    }

    let dirty = Personality {
        temperament: f32::NAN,
        affectionate: -12.0,
        curious: 180.0,
        boldness: f32::INFINITY,
    }
    .sanitized();
    assert_eq!(dirty.temperament, 50.0);
    assert_eq!(dirty.affectionate, 0.0);
    assert_eq!(dirty.curious, 100.0);
    assert_eq!(dirty.boldness, 100.0);
}

#[test]
fn genes_seed_distribution_and_sanitization_are_bounded() {
    let mut saw_low_meta = false;
    let mut saw_high_meta = false;
    for seed in 1u64..=200 {
        let g = Genes::from_seed(seed);
        assert_eq!(g, Genes::from_seed(seed));
        assert!(
            (GENE_METABOLISM_MIN..=GENE_METABOLISM_MAX).contains(&g.metabolism),
            "metabolism={}",
            g.metabolism
        );
        for v in [
            g.appetite,
            g.hydration,
            g.energy,
            g.cheer,
            g.vitality,
            g.physique,
        ] {
            assert!((GENE_OTHER_MIN..=GENE_OTHER_MAX).contains(&v), "gene={v}");
        }
        saw_low_meta |= g.metabolism < 0.95;
        saw_high_meta |= g.metabolism > 1.08;
    }
    assert!(saw_low_meta && saw_high_meta, "代谢基因应覆盖区间两端");

    let cleaned = Genes {
        appetite: f32::NAN,
        hydration: f32::INFINITY,
        energy: f32::NEG_INFINITY,
        metabolism: 0.0,
        cheer: -3.0,
        vitality: 5.0,
        physique: 0.5,
    }
    .sanitized();
    assert_eq!(cleaned.appetite, 1.0);
    assert_eq!(cleaned.hydration, 1.0);
    assert_eq!(cleaned.energy, 1.0);
    assert_eq!(cleaned.metabolism, GENE_METABOLISM_MIN);
    assert_eq!(cleaned.cheer, GENE_OTHER_MIN);
    assert_eq!(cleaned.vitality, GENE_OTHER_MAX);
    assert_eq!(cleaned.physique, GENE_OTHER_MIN);
}

#[test]
fn food_specs_and_taste_profile_sanitize_and_backfill() {
    assert_eq!(FOOD_KINDS.len(), FOOD_SPECS.len());
    for (kind, spec) in FOOD_KINDS.into_iter().zip(FOOD_SPECS) {
        assert_eq!(kind.spec(), spec);
        assert_eq!(spec.kind, kind);
        assert_eq!(food_spec_by_id(kind.id()), Some(spec));
        assert_eq!(FoodKind::parse(kind.label()), Some(kind));
        assert_eq!(spec.protein_g, 0.0);
        assert_eq!(spec.fat_g, 0.0);
        assert_eq!(spec.carb_g, 0.0);
        assert_eq!(spec.water_ml, 0.0);
        assert_eq!(spec.sodium_mg, 0.0);
    }
    assert_eq!(food_spec_by_id("unknown_food"), None);
    let meal = FoodKind::Meal.spec();
    assert_eq!(meal.health_delta(false), 1.0);
    assert_eq!(meal.health_delta(true), -0.3);

    let taste = TasteProfile::from_seed(42);
    assert_eq!(taste, TasteProfile::from_seed(42));
    for kind in FOOD_KINDS {
        let f = taste.factor_for(kind);
        assert!((TASTE_MIN..=TASTE_MAX).contains(&f), "{kind:?}={f}");
    }
    assert_eq!(taste.factor("missing_food"), 1.0);

    let mut dirty = TasteProfile::default();
    dirty.0.clear();
    dirty.0.insert(FOOD_ID_MEAL.to_string(), 2.5);
    dirty.0.insert(FOOD_ID_WATER.to_string(), 0.2);
    dirty.0.insert(FOOD_ID_TREAT_FISH.to_string(), f32::NAN);
    dirty.0.insert("   ".to_string(), 1.1);
    dirty.fill_missing_from(&taste);
    assert!(!dirty.0.contains_key("   "));
    assert_eq!(dirty.factor(FOOD_ID_MEAL), TASTE_MAX);
    assert_eq!(dirty.factor(FOOD_ID_WATER), TASTE_MIN);
    assert_eq!(dirty.factor(FOOD_ID_TREAT_FISH), 1.0);
    assert_eq!(
        dirty.factor(FOOD_ID_TREAT_TUBE),
        taste.factor(FOOD_ID_TREAT_TUBE)
    );
}

#[test]
fn cat_profile_sanitize_and_scaled_body_weight() {
    let profile_a = CatProfile::from_seed(777);
    assert_eq!(profile_a, CatProfile::from_seed(777));
    assert!(profile_a.frame_scale().is_finite() && profile_a.frame_scale() > 0.0);
    assert!(profile_a.bmr_multiplier().is_finite() && profile_a.bmr_multiplier() > 0.0);

    let needs = Needs::default();
    let base_kg = needs.body_weight_kg();
    assert!((needs.body_weight_kg_scaled(1.0, 1.0) - base_kg).abs() < 1e-6);
    assert!((needs.body_weight_kg_scaled(f32::NAN, 0.0) - base_kg).abs() < 1e-6);
    assert!((needs.body_weight_kg_scaled(-1.0, f32::INFINITY) - base_kg).abs() < 1e-6);
    let expected = profile_a.breed.frame_scale() * profile_a.sex.sex_frame() * base_kg;
    assert!((needs.body_weight_kg_for_profile(&profile_a) - expected).abs() < 1e-5);

    let mut dirty = CatProfile {
        personality: Personality {
            temperament: f32::NAN,
            affectionate: 150.0,
            curious: -20.0,
            boldness: f32::NEG_INFINITY,
        },
        genes: Genes {
            metabolism: 0.0,
            appetite: f32::NAN,
            ..Genes::default()
        },
        age_months: f32::INFINITY,
        ..CatProfile::default()
    };
    dirty.taste_profile.0.insert(FOOD_ID_MEAL.to_string(), 99.0);
    dirty.taste_profile.0.insert(String::new(), 1.0);
    dirty.sanitize();
    assert_eq!(dirty.personality.temperament, 50.0);
    assert_eq!(dirty.personality.affectionate, 100.0);
    assert_eq!(dirty.personality.curious, 0.0);
    assert_eq!(dirty.personality.boldness, 0.0);
    assert_eq!(dirty.genes.metabolism, GENE_METABOLISM_MIN);
    assert_eq!(dirty.genes.appetite, 1.0);
    assert_eq!(dirty.age_months, DEFAULT_AGE_MONTHS);
    assert_eq!(dirty.taste_profile.factor(FOOD_ID_MEAL), TASTE_MAX);
    assert!(!dirty.taste_profile.0.contains_key(""));
    assert!(dirty.bmr_multiplier().is_finite() && dirty.bmr_multiplier() > 0.0);
}

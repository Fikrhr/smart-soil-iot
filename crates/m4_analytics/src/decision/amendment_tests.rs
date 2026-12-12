use super::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn matches_spec_example_275_g_lime() {
    // Dokumen M4: pH 5.3, lempung, target 6.4 => 275 g/m².
    match recommend_soil_amendment(5.3, &AmendmentConfig::default())
        .unwrap()
        .unwrap()
    {
        AmendmentAction::ApplyAgriculturalLime {
            grams_per_m2,
            target_ph,
            ..
        } => {
            assert!(close(grams_per_m2, 275.0));
            assert!(close(target_ph, 6.4));
        }
        other => panic!("harusnya kapur, dapat {other:?}"),
    }
}

#[test]
fn lime_dose_scales_with_texture() {
    let dose = |t| {
        let cfg = AmendmentConfig::for_texture(t, 6.0, 7.0); // target 6.5
        recommend_soil_amendment(5.5, &cfg)
            .unwrap()
            .unwrap()
            .grams_per_m2()
    };
    assert!(close(dose(SoilTexture::Sandy), 150.0));
    assert!(close(dose(SoilTexture::Loamy), 250.0));
    assert!(close(dose(SoilTexture::Clayey), 350.0));
}

#[test]
fn alkaline_soil_gets_sulfur() {
    let cfg = AmendmentConfig::default(); // target 6.4, belerang 50 g/m² per pH
    match recommend_soil_amendment(7.4, &cfg).unwrap().unwrap() {
        AmendmentAction::ApplyElementalSulfur { grams_per_m2, .. } => {
            assert!(close(grams_per_m2, 50.0));
        }
        other => panic!("harusnya belerang, dapat {other:?}"),
    }
}

#[test]
fn no_action_inside_optimal_range() {
    let cfg = AmendmentConfig::default();
    assert_eq!(recommend_soil_amendment(6.0, &cfg).unwrap(), None);
    assert_eq!(recommend_soil_amendment(6.4, &cfg).unwrap(), None);
    assert_eq!(recommend_soil_amendment(6.8, &cfg).unwrap(), None);
}

#[test]
fn dose_grows_with_deviation() {
    let cfg = AmendmentConfig::default();
    let mild = recommend_soil_amendment(5.8, &cfg).unwrap().unwrap();
    let severe = recommend_soil_amendment(4.0, &cfg).unwrap().unwrap();
    assert!(severe.grams_per_m2() > mild.grams_per_m2());
}

#[test]
fn rejects_physically_invalid_ph() {
    let cfg = AmendmentConfig::default();
    assert!(recommend_soil_amendment(16.0, &cfg).is_err());
    assert!(recommend_soil_amendment(-0.5, &cfg).is_err());
    assert!(recommend_soil_amendment(f32::NAN, &cfg).is_err());
}

#[test]
fn rejects_invalid_range() {
    let cfg = AmendmentConfig {
        min_ph: 7.0,
        max_ph: 6.0,
        ..Default::default()
    };
    assert!(recommend_soil_amendment(5.0, &cfg).is_err());
}

#[test]
fn peatland_profile_matches_peat_ph_range() {
    let cfg = AmendmentConfig::peatland();
    assert_eq!(recommend_soil_amendment(4.5, &cfg).unwrap(), None);
    assert!(matches!(
        recommend_soil_amendment(3.0, &cfg).unwrap(),
        Some(AmendmentAction::ApplyAgriculturalLime { .. })
    ));
}

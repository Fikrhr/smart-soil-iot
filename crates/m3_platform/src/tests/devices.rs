use super::*;

fn new_device(name: &str) -> NewDevice {
    NewDevice {
        external_id: Some("ESP32-GAMBUT-01".into()),
        name: name.into(),
        region: Some("Samarinda".into()),
        plot_id: None,
        plant: Some("nanas".into()),
    }
}

#[test]
fn valid_device_is_accepted_and_trimmed() {
    let meta = DeviceMeta::from_new(new_device("  Node Utara  ")).unwrap();
    assert_eq!(meta.name, "Node Utara");
    assert_eq!(meta.external_id.as_deref(), Some("ESP32-GAMBUT-01"));
}

#[test]
fn blank_name_is_rejected() {
    assert!(matches!(
        DeviceMeta::from_new(new_device("   ")),
        Err(ContractError::Validation(_))
    ));
}

#[test]
fn overlong_name_is_rejected() {
    assert!(matches!(
        DeviceMeta::from_new(new_device(&"x".repeat(101))),
        Err(ContractError::Validation(_))
    ));
}

#[test]
fn blank_optional_text_becomes_none() {
    let mut new = new_device("A");
    new.region = Some("   ".into());
    new.external_id = None;
    let meta = DeviceMeta::from_new(new).unwrap();
    assert!(meta.region.is_none());
    assert!(meta.external_id.is_none());
}

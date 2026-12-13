use super::*;

fn new_plot(name: &str) -> NewPlot {
    NewPlot {
        name: name.into(),
        area_ha: None,
        plant: None,
    }
}

#[test]
fn valid_plot_is_trimmed_and_gets_uuid() {
    let meta = PlotMeta::from_new(new_plot("  Petak A  ")).unwrap();
    assert_eq!(meta.name, "Petak A");
    let other = PlotMeta::from_new(new_plot("Petak A")).unwrap();
    assert_ne!(meta.plot_id, other.plot_id);
}

#[test]
fn existing_id_is_kept() {
    let id = PlotId::new();
    let meta = PlotMeta::from_new_with_id(id, new_plot("Petak B")).unwrap();
    assert_eq!(meta.plot_id, id);
}

#[test]
fn empty_name_is_rejected() {
    assert!(PlotMeta::from_new(new_plot("   ")).is_err());
}

#[test]
fn area_is_validated() {
    let mut p = new_plot("X");
    p.area_ha = Some(0.0);
    assert!(PlotMeta::from_new(p).is_err());

    let mut p = new_plot("X");
    p.area_ha = Some(f64::NAN);
    assert!(PlotMeta::from_new(p).is_err());

    let mut p = new_plot("X");
    p.area_ha = Some(1.5);
    assert!(PlotMeta::from_new(p).is_ok());
}

#[test]
fn overlong_names_are_rejected() {
    assert!(PlotMeta::from_new(new_plot(&"a".repeat(100))).is_ok());
    assert!(PlotMeta::from_new(new_plot(&"a".repeat(101))).is_err());

    let mut p = new_plot("X");
    p.plant = Some("b".repeat(101));
    assert!(PlotMeta::from_new(p).is_err());
}

#[test]
fn plant_is_trimmed_and_blank_becomes_none() {
    let mut p = new_plot("X");
    p.plant = Some("  nanas ".into());
    assert_eq!(
        PlotMeta::from_new(p).unwrap().plant.as_deref(),
        Some("nanas")
    );

    let mut p = new_plot("X");
    p.plant = Some("   ".into());
    assert_eq!(PlotMeta::from_new(p).unwrap().plant, None);
}

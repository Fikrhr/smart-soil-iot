//! Server dashboard pakar M5 dengan beberapa data contoh, agar dashboard bisa
//! dilihat tanpa menunggu M1-M4. Jalankan: `cargo run -p m5_expert --example expert_dashboard`.

use std::sync::Arc;

use chrono::Utc;
use m5_expert::catalog::InMemoryPlantCatalog;
use m5_expert::knowledge_base::InMemoryRuleRepository;
use m5_expert::{api, VERSION};
use soil_contracts::{
    GrowthStage, PlantCatalog, PlantId, PlantProfile, PlotId, Priority, RiskKind, RiskLevel,
    RuleCondition, RuleRepository, TreatmentRule, UserId,
};
//async dan koneksi dan database
async fn seed(catalog: &InMemoryPlantCatalog, rules: &InMemoryRuleRepository) {
    let nanas = PlantId::new("nanas");
    let padi = PlantId::new("padi-gambut");

    catalog
        .add_plant(PlantProfile {
            plant_id: nanas.clone(),
            display_name: "Nanas".into(),
            applicable_stages: vec![GrowthStage::Flowering, GrowthStage::Fruiting],
            notes: Some("Peka waterlogging; butuh drainase baik".into()),
        })
        .await
        .expect("seed tanaman nanas");

    catalog
        .add_plant(PlantProfile {
            plant_id: padi.clone(),
            display_name: "Padi Gambut".into(),
            applicable_stages: vec![],
            notes: Some("Toleran air tinggi".into()),
        })
        .await
        .expect("seed tanaman padi");

    for (name, plant) in [("Petak demo nanas", &nanas), ("Petak demo padi", &padi)] {
        let plot_id = PlotId::new();
        catalog
            .assign_plot(plot_id, plant.clone())
            .await
            .unwrap_or_else(|e| panic!("gagal memetakan {name}: {e}"));
    }

    rules
        .upsert_rule(TreatmentRule {
            rule_id: "R-NANAS-DRY".into(),
            plant_id: nanas.clone(),
            stage: Some(GrowthStage::Flowering),
            condition: RuleCondition {
                risk_kind: RiskKind::Dryness,
                min_level: RiskLevel::High,
            },
            action: "Siram nanas 2x sehari selama fase berbunga".into(),
            priority: Priority::Urgent,
            rationale: "Nanas sensitif kekeringan saat berbunga; risiko gagal bakal buah".into(),
            version: String::new(),
            authored_by: UserId::new(),
            updated_at: Utc::now(),
        })
        .await
        .expect("seed aturan nanas");
}

#[tokio::main]
async fn main() {
    let catalog = Arc::new(InMemoryPlantCatalog::new());
    let rules = Arc::new(InMemoryRuleRepository::new());
    seed(&catalog, &rules).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3001")
        .await
        .expect("port 3001 dipakai program lain?");
    println!("Dashboard pakar M5 ({VERSION}): http://127.0.0.1:3001");
    axum::serve(listener, api::router(catalog, rules))
        .await
        .expect("server berhenti");
}

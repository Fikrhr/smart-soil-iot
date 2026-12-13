//! Katalog tanaman untuk dashboard pakar: "tambah tanaman" dan
//! "filter nama tanaman yang ditanam".

use std::collections::HashMap;
use std::sync::RwLock;

use async_trait::async_trait;
use soil_contracts::{ContractError, PlantCatalog, PlantId, PlantProfile, PlotId, Result};

/// Implementasi `PlantCatalog` di memori. Menyimpan daftar tanaman yang didaftarkan
/// pakar beserta pemetaan petak -> tanaman yang sedang ditanam di petak itu.
#[derive(Default)]
pub struct InMemoryPlantCatalog {
    plants: RwLock<HashMap<PlantId, PlantProfile>>,
    plot_assignments: RwLock<HashMap<PlotId, PlantId>>,
}

impl InMemoryPlantCatalog {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl PlantCatalog for InMemoryPlantCatalog {
    async fn list_plants(&self) -> Result<Vec<PlantProfile>> {
        let guard = self
            .plants
            .read()
            .map_err(|_| ContractError::Storage("lock katalog tanaman rusak".into()))?;

        let mut plants: Vec<PlantProfile> = guard.values().cloned().collect();
        plants.sort_by(|a, b| a.plant_id.0.cmp(&b.plant_id.0));
        Ok(plants)
    }

    async fn add_plant(&self, profile: PlantProfile) -> Result<()> {
        let mut guard = self
            .plants
            .write()
            .map_err(|_| ContractError::Storage("lock katalog tanaman rusak".into()))?;

        if guard.contains_key(&profile.plant_id) {
            return Err(ContractError::Validation(format!(
                "tanaman '{}' sudah terdaftar",
                profile.plant_id
            )));
        }

        guard.insert(profile.plant_id.clone(), profile);
        Ok(())
    }
    //assign plot
    async fn assign_plot(&self, plot_id: PlotId, plant_id: PlantId) -> Result<()> {
        {
            let plants = self
                .plants
                .read()
                .map_err(|_| ContractError::Storage("lock katalog tanaman rusak".into()))?;

            if !plants.contains_key(&plant_id) {
                return Err(ContractError::NotFound(format!(
                    "tanaman '{plant_id}' belum terdaftar di katalog"
                )));
            }
        }

        let mut assignments = self
            .plot_assignments
            .write()
            .map_err(|_| ContractError::Storage("lock pemetaan petak rusak".into()))?;
        assignments.insert(plot_id, plant_id);
        Ok(())
    }

    async fn plots_by_plant(&self, plant_id: &PlantId) -> Result<Vec<PlotId>> {
        let guard = self
            .plot_assignments
            .read()
            .map_err(|_| ContractError::Storage("lock pemetaan petak rusak".into()))?;

        Ok(guard
            .iter()
            .filter(|(_, p)| *p == plant_id)
            .map(|(plot, _)| *plot)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str) -> PlantProfile {
        PlantProfile {
            plant_id: PlantId::new(id),
            display_name: id.to_string(),
            applicable_stages: vec![],
            notes: None,
        }
    }

    #[tokio::test]
    async fn add_plant_then_list_returns_it() {
        let catalog = InMemoryPlantCatalog::new();
        catalog.add_plant(profile("nanas")).await.unwrap();

        let plants = catalog.list_plants().await.unwrap();
        assert_eq!(plants.len(), 1);
        assert_eq!(plants[0].plant_id, PlantId::new("nanas"));
    }

    #[tokio::test]
    async fn add_plant_rejects_duplicate_id() {
        let catalog = InMemoryPlantCatalog::new();
        catalog.add_plant(profile("nanas")).await.unwrap();

        let err = catalog.add_plant(profile("nanas")).await.unwrap_err();
        assert!(matches!(err, ContractError::Validation(_)));
    }

    #[tokio::test]
    async fn assign_plot_requires_known_plant() {
        let catalog = InMemoryPlantCatalog::new();
        let err = catalog
            .assign_plot(PlotId::new(), PlantId::new("nanas"))
            .await
            .unwrap_err();
        assert!(matches!(err, ContractError::NotFound(_)));
    }

    #[tokio::test]
    async fn plots_by_plant_filters_by_assignment() {
        let catalog = InMemoryPlantCatalog::new();
        catalog.add_plant(profile("nanas")).await.unwrap();
        catalog.add_plant(profile("padi-gambut")).await.unwrap();

        let (plot_nanas, plot_padi) = (PlotId::new(), PlotId::new());
        catalog
            .assign_plot(plot_nanas, PlantId::new("nanas"))
            .await
            .unwrap();
        catalog
            .assign_plot(plot_padi, PlantId::new("padi-gambut"))
            .await
            .unwrap();

        let nanas_plots = catalog
            .plots_by_plant(&PlantId::new("nanas"))
            .await
            .unwrap();
        assert_eq!(nanas_plots, vec![plot_nanas]);

        let unknown_plots = catalog
            .plots_by_plant(&PlantId::new("jagung"))
            .await
            .unwrap();
        assert!(unknown_plots.is_empty());
    }
}

//! Handler dashboard pakar untuk katalog tanaman (fitur "tambah tanaman").

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use soil_contracts::{GrowthStage, PlantId, PlantProfile};

use super::{bad_request, ApiError, ApiResult, AppState};
use crate::plant_slug;

pub(super) async fn list_plants(State(s): State<AppState>) -> ApiResult<Vec<PlantProfile>> {
    Ok(Json(s.catalog.list_plants().await?))
}

/// Fitur "tambah tanaman": form dashboard mengirim profil tanaman baru.
///
/// Cukup `display_name`; `plant_id` boleh dikosongkan dan diturunkan dari nama
/// (mis. "Padi Gambut" -> "padi-gambut"). Bila diisi, `plant_id` dinormalkan dengan
/// aturan yang sama (`plant_slug`) agar cocok dengan kunci aturan dan teks tanaman M3.
#[derive(Deserialize)]
pub(super) struct NewPlantRequest {
    #[serde(default)]
    plant_id: Option<String>,
    display_name: String,
    #[serde(default)]
    applicable_stages: Vec<GrowthStage>,
    #[serde(default)]
    notes: Option<String>,
}

pub(super) async fn add_plant(
    State(s): State<AppState>,
    Json(req): Json<NewPlantRequest>,
) -> Result<(StatusCode, Json<PlantProfile>), ApiError> {
    let display_name = req.display_name.trim().to_string();
    if display_name.is_empty() {
        return Err(bad_request("nama tanaman tidak boleh kosong"));
    }

    let given_id = req.plant_id.as_deref().map(str::trim).unwrap_or_default();
    let plant_id = plant_slug(if given_id.is_empty() {
        &display_name
    } else {
        given_id
    });
    if plant_id.is_empty() {
        return Err(bad_request(
            "nama/id tanaman harus memuat minimal satu huruf atau angka",
        ));
    }

    let notes = req
        .notes
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());

    let profile = PlantProfile {
        plant_id: PlantId::new(plant_id),
        display_name,
        applicable_stages: req.applicable_stages,
        notes,
    };
    s.catalog.add_plant(profile.clone()).await?;
    Ok((StatusCode::CREATED, Json(profile)))
}

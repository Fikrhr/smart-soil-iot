//! Handler dashboard pakar untuk basis aturan perlakuan (fitur "tambah data
//! rekomendasi/perlakuan tanaman").

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use soil_contracts::{
    ContractError, GrowthStage, PlantId, Priority, RiskKind, RiskLevel, RuleCondition,
    TreatmentRule, UserId,
};

use super::{bad_request, ApiError, ApiResult, AppState};
use crate::plant_slug;

#[derive(Deserialize)]
pub(super) struct ListRulesQuery {
    plant_id: String,
}

pub(super) async fn list_rules(
    State(s): State<AppState>,
    Query(q): Query<ListRulesQuery>,
) -> ApiResult<Vec<TreatmentRule>> {
    let plant_id = PlantId::new(q.plant_id);
    Ok(Json(s.rules.list_rules(&plant_id).await?))
}

/// Fitur "tambah data rekomendasi/perlakuan tanaman": form dashboard pakar.
/// `version` dan `updated_at` ditentukan server (naik otomatis), bukan oleh klien.
///
/// Yang wajib hanya tanaman, risiko pemicu, ambang, tindakan, dan prioritas.
/// `rule_id` dikosongkan = dibuat otomatis (`R-NANAS-DRY-1`, ...); diisi dengan id
/// aturan yang sudah ada = menyimpan versi baru aturan itu. `rationale` opsional.
#[derive(Deserialize)]
pub(super) struct NewRuleRequest {
    #[serde(default)]
    rule_id: Option<String>,
    plant_id: String,
    #[serde(default)]
    stage: Option<GrowthStage>,
    risk_kind: RiskKind,
    min_level: RiskLevel,
    action: String,
    priority: Priority,
    #[serde(default)]
    rationale: Option<String>,
    /// Dikosongkan jika dashboard belum punya login pakar; server membuat id anonim.
    #[serde(default)]
    authored_by: Option<UserId>,
}

fn risk_code(kind: RiskKind) -> &'static str {
    match kind {
        RiskKind::Waterlogging => "WET",
        RiskKind::Dryness => "DRY",
        RiskKind::PhShift => "PH",
        RiskKind::EcAnomaly => "EC",
    }
}

/// Id otomatis `R-<TANAMAN>-<RISIKO>-<n>` pertama yang belum dipakai aturan tanaman itu,
/// agar aturan baru tidak diam-diam menimpa (menjadi versi baru dari) aturan lain.
fn generate_rule_id(plant: &PlantId, kind: RiskKind, existing: &[TreatmentRule]) -> String {
    let prefix = format!("R-{}-{}", plant.0.to_uppercase(), risk_code(kind));
    (1..)
        .map(|n| format!("{prefix}-{n}"))
        .find(|candidate| !existing.iter().any(|r| &r.rule_id == candidate))
        .expect("deret bilangan asli tak berhingga")
}

pub(super) async fn upsert_rule(
    State(s): State<AppState>,
    Json(req): Json<NewRuleRequest>,
) -> Result<(StatusCode, Json<TreatmentRule>), ApiError> {
    if req.action.trim().is_empty() {
        return Err(bad_request("action tidak boleh kosong"));
    }

    let plant_id = PlantId::new(plant_slug(&req.plant_id));
    if plant_id.0.is_empty() {
        return Err(bad_request("tanaman tidak boleh kosong"));
    }
    let known = s
        .catalog
        .list_plants()
        .await?
        .iter()
        .any(|p| p.plant_id == plant_id);
    if !known {
        return Err(ApiError(ContractError::NotFound(format!(
            "tanaman '{plant_id}' belum terdaftar di katalog"
        ))));
    }

    let existing = s.rules.list_rules(&plant_id).await?;
    let rule_id = match req.rule_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => generate_rule_id(&plant_id, req.risk_kind, &existing),
    };

    s.rules
        .upsert_rule(TreatmentRule {
            rule_id: rule_id.clone(),
            plant_id: plant_id.clone(),
            stage: req.stage,
            condition: RuleCondition {
                risk_kind: req.risk_kind,
                min_level: req.min_level,
            },
            action: req.action.trim().to_string(),
            priority: req.priority,
            rationale: req.rationale.unwrap_or_default().trim().to_string(),
            version: String::new(), // ditentukan ulang oleh RuleRepository::upsert_rule.
            authored_by: req.authored_by.unwrap_or_else(UserId::new),
            updated_at: Utc::now(),
        })
        .await?;

    // RuleRepository::upsert_rule tidak mengembalikan versi barunya; ambil lagi agar
    // dashboard tahu nomor versi yang baru saja disimpan.
    let saved = s
        .rules
        .list_rules(&plant_id)
        .await?
        .into_iter()
        .find(|r| r.rule_id == rule_id)
        .ok_or_else(|| ContractError::Internal("aturan tersimpan tapi tidak ditemukan".into()))?;

    Ok((StatusCode::CREATED, Json(saved)))
}

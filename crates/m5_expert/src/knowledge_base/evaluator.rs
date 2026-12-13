//! Mesin evaluasi yang membaca aturan pakar dari [`super::InMemoryRuleRepository`]
//! (diisi lewat dashboard pakar M5), menggantikan `if/else` tetap di
//! [`crate::BasicRuleEvaluator`] begitu pakar sudah mengisi aturan untuk tanaman
//! tertentu.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use soil_contracts::{
    AnalysisResult, GrowthStage, PlantId, Plugin, PluginHost, PluginKind, PluginMeta, Provenance,
    Recommendation, Result, RuleEvaluator, RuleRef, RuleRepository, TreatmentRule,
};

use crate::{level_of, min_confidence, BasicRuleEvaluator};

pub const ID: &str = "m5.knowledge_base_rules";
pub const VERSION: &str = "0.1.0";

/// Memilih aturan pakar yang paling relevan: cocok tanaman (lewat `list_rules`),
/// cocok fase tumbuh (atau berlaku semua fase), dan kondisi risikonya terpenuhi.
/// Di antara yang cocok, dipilih prioritas tertinggi; seri dipecahkan dengan
/// mengutamakan aturan yang spesifik ke satu fase tumbuh dibanding yang umum.
fn select_matching_rule(
    rules: &[TreatmentRule],
    stage: GrowthStage,
    analysis: &AnalysisResult,
) -> Option<TreatmentRule> {
    rules
        .iter()
        .filter(|rule| rule.stage.is_none_or(|s| s == stage))
        .filter(|rule| level_of(analysis, rule.condition.risk_kind) >= rule.condition.min_level)
        .max_by_key(|rule| (rule.priority, rule.stage.is_some()))
        .cloned()
}

fn recommendation_from_rule(
    plant: &PlantId,
    stage: GrowthStage,
    analysis: &AnalysisResult,
    rule: &TreatmentRule,
) -> Recommendation {
    let level = level_of(analysis, rule.condition.risk_kind);

    let mut condition_line = format!(
        "{}: risiko {:?} berstatus {:?} (ambang {:?})",
        rule.rule_id, rule.condition.risk_kind, level, rule.condition.min_level
    );
    let rationale = rule.rationale.trim();
    if rationale.is_empty() {
        condition_line.push('.');
    } else {
        condition_line.push_str(&format!(" -> {rationale}"));
    }

    let explanation = vec![
        format!(
            "Tanaman {plant}, fase {stage:?}; aturan pakar {} ({}) menyala.",
            rule.rule_id, rule.version
        ),
        condition_line,
    ];

    Recommendation {
        plot_id: analysis.plot_id,
        plant_id: plant.clone(),
        stage,
        action: rule.action.clone(),
        priority: rule.priority,
        confidence: min_confidence(analysis),
        explanation,
        fired_rules: vec![RuleRef {
            rule_id: rule.rule_id.clone(),
            rule_version: rule.version.clone(),
        }],
        provenance: Provenance {
            source: ID.into(),
            version: VERSION.into(),
            method: "expert_knowledge_base".into(),
            inputs: vec![
                format!("analysis_source={}", analysis.provenance.source),
                format!("rule_id={}", rule.rule_id),
                format!("rule_version={}", rule.version),
                format!("authored_by={}", rule.authored_by),
            ],
            generated_at: Utc::now(),
        },
    }
}

/// `RuleEvaluator` yang membaca aturan dari [`super::InMemoryRuleRepository`] (lewat
/// trait `RuleRepository`) sebelum jatuh ke [`crate::BasicRuleEvaluator`] bila belum
/// ada aturan yang cocok untuk tanaman/fase/kondisi tersebut.
#[derive(Clone)]
pub struct KnowledgeBaseRuleEvaluator {
    rules: Arc<dyn RuleRepository>,
    fallback: BasicRuleEvaluator,
}

impl KnowledgeBaseRuleEvaluator {
    pub fn new(rules: Arc<dyn RuleRepository>) -> Self {
        Self {
            rules,
            fallback: BasicRuleEvaluator,
        }
    }
}

#[async_trait]
impl RuleEvaluator for KnowledgeBaseRuleEvaluator {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: ID.into(),
            name: "Expert knowledge-base rules".into(),
            version: VERSION.into(),
            kind: PluginKind::PlantModule,
            description: "Aturan perlakuan per tanaman yang ditulis pakar lewat dashboard, \
                dengan fallback ke aturan dasar"
                .into(),
            requires_contracts_major: 0,
        }
    }
    //
    async fn evaluate(
        &self,
        plant: &PlantId,
        stage: GrowthStage,
        analysis: &AnalysisResult,
    ) -> Result<Recommendation> {
        let rules = self.rules.list_rules(plant).await?;

        match select_matching_rule(&rules, stage, analysis) {
            Some(rule) => Ok(recommendation_from_rule(plant, stage, analysis, &rule)),
            None => self.fallback.evaluate(plant, stage, analysis).await,
        }
    }
}

impl Plugin for KnowledgeBaseRuleEvaluator {
    fn meta(&self) -> PluginMeta {
        RuleEvaluator::meta(self)
    }

    fn register(&self, host: &mut dyn PluginHost) -> Result<()> {
        host.register_rule_evaluator(Arc::new(self.clone()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge_base::InMemoryRuleRepository;
    use soil_contracts::{
        Confidence, PlotId, Priority, RiskKind, RiskLevel, RiskScore, RuleCondition, UserId,
    };

    fn analysis(wet: RiskLevel, dry: RiskLevel) -> AnalysisResult {
        let now = Utc::now();
        let score = |kind, level| RiskScore {
            kind,
            score: 0.5,
            level,
            confidence: Confidence::new(0.9),
        };
        AnalysisResult {
            plot_id: PlotId::new(),
            window_from: now,
            window_to: now,
            risks: vec![
                score(RiskKind::Waterlogging, wet),
                score(RiskKind::Dryness, dry),
            ],
            anomalies: vec![],
            trends: vec![],
            sample_count: 24,
            provenance: Provenance {
                source: "test".into(),
                version: "0".into(),
                method: "manual".into(),
                inputs: vec![],
                generated_at: now,
            },
        }
    }

    fn rule(rule_id: &str, plant: &str, stage: Option<GrowthStage>, action: &str) -> TreatmentRule {
        TreatmentRule {
            rule_id: rule_id.into(),
            plant_id: PlantId::new(plant),
            stage,
            condition: RuleCondition {
                risk_kind: RiskKind::Dryness,
                min_level: RiskLevel::High,
            },
            action: action.into(),
            priority: Priority::Urgent,
            rationale: "kekeringan tinggi khas fase berbunga nanas".into(),
            version: "unset".into(),
            authored_by: UserId::new(),
            updated_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn evaluator_uses_plant_specific_rule_when_condition_matches() {
        let repo = Arc::new(InMemoryRuleRepository::new());
        repo.upsert_rule(rule(
            "R-NANAS-DRY",
            "nanas",
            Some(GrowthStage::Flowering),
            "Siram nanas 2x sehari selama fase berbunga",
        ))
        .await
        .unwrap();

        let evaluator = KnowledgeBaseRuleEvaluator::new(repo);
        let rec = evaluator
            .evaluate(
                &PlantId::new("nanas"),
                GrowthStage::Flowering,
                &analysis(RiskLevel::Low, RiskLevel::Critical),
            )
            .await
            .unwrap();

        assert_eq!(rec.action, "Siram nanas 2x sehari selama fase berbunga");
        assert_eq!(rec.fired_rules[0].rule_id, "R-NANAS-DRY");
        assert_eq!(rec.fired_rules[0].rule_version, "v1");
    }

    #[tokio::test]
    async fn empty_rationale_does_not_leave_dangling_arrow_in_explanation() {
        let repo = Arc::new(InMemoryRuleRepository::new());
        let mut r = rule("R-NANAS-DRY", "nanas", None, "Siram nanas pagi hari");
        r.rationale = "  ".into();
        repo.upsert_rule(r).await.unwrap();

        let rec = KnowledgeBaseRuleEvaluator::new(repo)
            .evaluate(
                &PlantId::new("nanas"),
                GrowthStage::Vegetative,
                &analysis(RiskLevel::Low, RiskLevel::Critical),
            )
            .await
            .unwrap();

        assert_eq!(rec.fired_rules[0].rule_id, "R-NANAS-DRY");
        assert!(rec.explanation.iter().all(|line| !line.contains("->")));
        assert!(rec.explanation[1].ends_with('.'));
    }

    #[tokio::test]
    async fn evaluator_falls_back_when_no_rule_matches() {
        let repo = Arc::new(InMemoryRuleRepository::new());
        let evaluator = KnowledgeBaseRuleEvaluator::new(repo);

        let rec = evaluator
            .evaluate(
                &PlantId::new("nanas"),
                GrowthStage::Vegetative,
                &analysis(RiskLevel::Low, RiskLevel::Low),
            )
            .await
            .unwrap();

        assert_eq!(rec.fired_rules[0].rule_id, "R-OK-01");
    }

    #[tokio::test]
    async fn evaluator_ignores_rule_for_different_growth_stage() {
        let repo = Arc::new(InMemoryRuleRepository::new());
        repo.upsert_rule(rule(
            "R-NANAS-DRY",
            "nanas",
            Some(GrowthStage::Flowering),
            "Siram nanas",
        ))
        .await
        .unwrap();

        let evaluator = KnowledgeBaseRuleEvaluator::new(repo);
        let rec = evaluator
            .evaluate(
                &PlantId::new("nanas"),
                GrowthStage::Seedling,
                &analysis(RiskLevel::Low, RiskLevel::Critical),
            )
            .await
            .unwrap();

        // Fase tidak cocok -> jatuh ke fallback dasar, tetap menangani kekeringan.
        assert_eq!(rec.fired_rules[0].rule_id, "R-DRY-01");
    }

    /// Pakar bisa menulis aturan berbasis `RiskKind::PhShift`/`EcAnomaly` walau M4
    /// tidak pernah mengisi `RiskScore` untuk kind itu di `AnalysisResult::risks` --
    /// selama M4 melaporkan lonjakannya lewat `AnalysisResult::anomalies` (deteksi
    /// acid shock / stres salinitas). M5 tetap yang menentukan tanaman & fase mana
    /// yang peduli pada kind risiko ini.
    #[tokio::test]
    async fn evaluator_uses_ph_rule_triggered_by_m4_anomaly_not_risk_score() {
        use soil_contracts::Anomaly;

        let repo = Arc::new(InMemoryRuleRepository::new());
        repo.upsert_rule(TreatmentRule {
            rule_id: "R-NANAS-PH".into(),
            plant_id: PlantId::new("nanas"),
            stage: None,
            condition: RuleCondition {
                risk_kind: RiskKind::PhShift,
                min_level: RiskLevel::High,
            },
            action: "Tambahkan kapur dolomit, cek pH ulang 24 jam".into(),
            priority: Priority::Urgent,
            rationale: "Lonjakan asam mendadak berisiko merusak akar nanas".into(),
            version: "unset".into(),
            authored_by: UserId::new(),
            updated_at: Utc::now(),
        })
        .await
        .unwrap();

        let mut data = analysis(RiskLevel::Low, RiskLevel::Low);
        data.anomalies.push(Anomaly {
            ts: data.window_to,
            parameter: soil_contracts::Parameter::Ph,
            description: "acid shock".into(),
            severity: RiskLevel::Critical,
        });

        let evaluator = KnowledgeBaseRuleEvaluator::new(repo);
        let rec = evaluator
            .evaluate(&PlantId::new("nanas"), GrowthStage::Vegetative, &data)
            .await
            .unwrap();

        assert_eq!(rec.fired_rules[0].rule_id, "R-NANAS-PH");
        assert_eq!(rec.action, "Tambahkan kapur dolomit, cek pH ulang 24 jam");
    }
}

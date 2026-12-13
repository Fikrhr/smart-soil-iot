//! Adapters that make plugins look like ordinary contract trait objects.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::Serialize;
use soil_contracts::{
    AnalysisResult, Analyzer, GrowthStage, PlantId, PluginMeta, ReadingWindow, Recommendation,
    Result, RuleEvaluator,
};

use crate::abi::{EvaluateRequest, METHOD_ANALYZE, METHOD_EVALUATE};
use crate::native::NativeLibrary;

/// Call statistics of one plugin, shared between its adapters and the registry.
#[derive(Debug, Default)]
pub struct Health {
    calls: AtomicU64,
    failures: AtomicU64,
    consecutive_failures: AtomicU32,
    last_error: Mutex<Option<String>>,
}

/// Point-in-time copy of [`Health`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HealthReport {
    /// Total calls.
    pub calls: u64,
    /// Total failed calls.
    pub failures: u64,
    /// Failed calls since the last success.
    pub consecutive_failures: u32,
    /// Most recent error message.
    pub last_error: Option<String>,
}

impl Health {
    /// Records the outcome of one call.
    pub fn record<T>(&self, result: &Result<T>) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        match result {
            Ok(_) => self.consecutive_failures.store(0, Ordering::Relaxed),
            Err(error) => {
                self.failures.fetch_add(1, Ordering::Relaxed);
                self.consecutive_failures.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut last) = self.last_error.lock() {
                    *last = Some(error.to_string());
                }
            }
        }
    }

    /// Clears the consecutive failure counter, for example after a manual re-enable.
    pub fn reset(&self) {
        self.consecutive_failures.store(0, Ordering::Relaxed);
    }

    /// Failed calls since the last success.
    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures.load(Ordering::Relaxed)
    }

    /// Copies the counters.
    pub fn report(&self) -> HealthReport {
        HealthReport {
            calls: self.calls.load(Ordering::Relaxed),
            failures: self.failures.load(Ordering::Relaxed),
            consecutive_failures: self.consecutive_failures(),
            last_error: self.last_error.lock().ok().and_then(|last| last.clone()),
        }
    }
}

/// Wraps any analyzer and records call health.
pub struct GuardedAnalyzer {
    inner: Arc<dyn Analyzer>,
    health: Arc<Health>,
}

impl GuardedAnalyzer {
    /// Wraps `inner`, reporting into `health`.
    pub fn new(inner: Arc<dyn Analyzer>, health: Arc<Health>) -> Self {
        Self { inner, health }
    }
}

#[async_trait]
impl Analyzer for GuardedAnalyzer {
    fn meta(&self) -> PluginMeta {
        self.inner.meta()
    }

    async fn analyze(&self, window: &ReadingWindow) -> Result<AnalysisResult> {
        let result = self.inner.analyze(window).await;
        self.health.record(&result);
        result
    }
}

/// Wraps any rule evaluator and records call health.
pub struct GuardedRuleEvaluator {
    inner: Arc<dyn RuleEvaluator>,
    health: Arc<Health>,
}

impl GuardedRuleEvaluator {
    /// Wraps `inner`, reporting into `health`.
    pub fn new(inner: Arc<dyn RuleEvaluator>, health: Arc<Health>) -> Self {
        Self { inner, health }
    }
}

#[async_trait]
impl RuleEvaluator for GuardedRuleEvaluator {
    fn meta(&self) -> PluginMeta {
        self.inner.meta()
    }

    async fn evaluate(
        &self,
        plant: &PlantId,
        stage: GrowthStage,
        analysis: &AnalysisResult,
    ) -> Result<Recommendation> {
        let result = self.inner.evaluate(plant, stage, analysis).await;
        self.health.record(&result);
        result
    }
}

/// [`Analyzer`] backed by a dynamic library.
pub struct DynAnalyzer {
    meta: PluginMeta,
    library: Arc<NativeLibrary>,
}

impl DynAnalyzer {
    /// Creates the adapter for an opened library.
    pub fn new(meta: PluginMeta, library: Arc<NativeLibrary>) -> Self {
        Self { meta, library }
    }
}

#[async_trait]
impl Analyzer for DynAnalyzer {
    fn meta(&self) -> PluginMeta {
        self.meta.clone()
    }

    async fn analyze(&self, window: &ReadingWindow) -> Result<AnalysisResult> {
        self.library.call(METHOD_ANALYZE, window)
    }
}

/// [`RuleEvaluator`] backed by a dynamic library.
pub struct DynRuleEvaluator {
    meta: PluginMeta,
    library: Arc<NativeLibrary>,
}

impl DynRuleEvaluator {
    /// Creates the adapter for an opened library.
    pub fn new(meta: PluginMeta, library: Arc<NativeLibrary>) -> Self {
        Self { meta, library }
    }
}

#[async_trait]
impl RuleEvaluator for DynRuleEvaluator {
    fn meta(&self) -> PluginMeta {
        self.meta.clone()
    }

    async fn evaluate(
        &self,
        plant: &PlantId,
        stage: GrowthStage,
        analysis: &AnalysisResult,
    ) -> Result<Recommendation> {
        let request = EvaluateRequest {
            plant: plant.clone(),
            stage,
            analysis: analysis.clone(),
        };
        self.library.call(METHOD_EVALUATE, &request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soil_contracts::ContractError;

    #[test]
    fn health_counts_consecutive_failures() {
        let health = Health::default();
        let fail: Result<()> = Err(ContractError::Internal("x".into()));
        health.record(&fail);
        health.record(&fail);
        assert_eq!(health.consecutive_failures(), 2);
        health.record(&Ok(()));
        let report = health.report();
        assert_eq!(report.calls, 3);
        assert_eq!(report.failures, 2);
        assert_eq!(report.consecutive_failures, 0);
        assert!(report.last_error.unwrap().contains('x'));
    }
}

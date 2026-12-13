//! Dynamic plugin wrapping the M4 threshold risk analyzer.

m6_plugin::export_plugin!(analyzer, m4_analytics::ThresholdAnalyzer);

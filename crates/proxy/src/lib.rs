//! Kordwin ProxyManager core: config model, rules, Egress (single egress controller),
//! hot-switch manager and background runtime.

pub mod config;
pub mod diagnose;
pub mod egress;
pub mod relay;
pub mod runtime;
pub mod system_proxy;

pub use config::{
    manual_config_from_parts, manual_config_from_url, AuthRef, ConfigError, ProxyConfig,
    ProxyConfigDoc, ProxyMode, Rule, RuleAction, DEFAULT_CRED_TARGET, DEFAULT_TIMEOUT_MS,
};
pub use diagnose::{
    default_probe_targets, diagnose, DiagnosisReport, FailureKind, ProbeTarget, TargetResult,
};
pub use egress::{Egress, EgressManager, ExitIpOutcome};
pub use system_proxy::SystemProxySnapshot;

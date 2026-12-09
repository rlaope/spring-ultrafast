//! Live auto-configuration results from the native Boot bean-factory run.
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

#[derive(Clone, Default)]
pub struct ConditionReport(Arc<RwLock<Report>>);

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub positive_matches: BTreeMap<String, Vec<Outcome>>,
    pub negative_matches: BTreeMap<String, Negative>,
    pub exclusions: Vec<String>,
    pub unconditional_classes: Vec<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Outcome {
    pub condition: &'static str,
    pub message: String,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Negative {
    pub not_matched: Vec<Outcome>,
    pub matched: Vec<Outcome>,
}

impl ConditionReport {
    pub fn snapshot(&self) -> Option<Report> {
        self.0.read().ok().map(|state| state.clone())
    }

    pub(crate) fn store(&self, report: Report) -> Result<(), crate::BootError> {
        *self
            .0
            .write()
            .map_err(|_| crate::BootError::Config("Boot condition report unavailable".into()))? =
            report;
        Ok(())
    }
}

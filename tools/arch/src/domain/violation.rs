use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Violation {
    pub rule_id: String,
    pub principle: String,
    pub file: String,
    pub line: usize,
    pub subject: Option<String>,
    pub summary: String,
    pub explanation: String,
    pub remedy: String,
    pub authority: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CheckReport {
    pub scanned_files: usize,
    pub scanned_types: usize,
    pub evaluated_edges: usize,
    pub manifest_notices: Vec<String>,
    pub violations: Vec<Violation>,
}

impl CheckReport {
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }
}

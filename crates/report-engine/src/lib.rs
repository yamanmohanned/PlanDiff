//! Review reports (PDF and Excel) generated from the authoritative
//! `ComparisonResult.changes`, never from UI state, plus the review-decision
//! history shared by the reports and the desktop app.
//!
//! Every report format has a validator that reads the produced bytes back and
//! checks them against the records: the desktop app refuses to write a report
//! that fails its validator.

mod pdf;
mod shaping;
mod xlsx;

pub use pdf::{to_pdf, validate_pdf};
pub use xlsx::{to_xlsx, validate_xlsx};

use plandiff_contracts::{ChangeRecord, ComparisonResult, ReviewStatus};

/// Report options. Comes from the project's report settings.
#[derive(Debug, Clone)]
pub struct ReportContext {
    pub project_name: String,
    /// Printed as the report author; empty means "not stated".
    pub author: String,
    pub include_dismissed: bool,
    /// When the report was generated (ms since the Unix epoch, UTC).
    pub generated_at_ms: u64,
}

impl Default for ReportContext {
    fn default() -> Self {
        Self { project_name: String::new(), author: String::new(), include_dismissed: true, generated_at_ms: 0 }
    }
}

/// The records a report lists, in authoritative order, with their 1-based
/// number in the full comparison (numbers do not shift when dismissed changes
/// are left out, so they match the app).
pub fn report_records<'a>(result: &'a ComparisonResult, ctx: &ReportContext) -> Vec<(usize, &'a ChangeRecord)> {
    result
        .changes
        .iter()
        .enumerate()
        .filter(|(_, c)| ctx.include_dismissed || c.review_status != ReviewStatus::Dismissed)
        .map(|(i, c)| (i + 1, c))
        .collect()
}

pub fn status_label(s: ReviewStatus) -> &'static str {
    match s {
        ReviewStatus::Pending => "Pending",
        ReviewStatus::Confirmed => "Confirmed",
        ReviewStatus::Dismissed => "Dismissed",
        ReviewStatus::RequiresClarification => "Requires clarification",
        ReviewStatus::Resolved => "Resolved",
    }
}

pub const STATUSES: [ReviewStatus; 5] = [
    ReviewStatus::Pending,
    ReviewStatus::Confirmed,
    ReviewStatus::RequiresClarification,
    ReviewStatus::Resolved,
    ReviewStatus::Dismissed,
];

/// One entry of the review-decision history.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub at_ms: u64,
    pub author: String,
    /// 1-based change number in the comparison.
    pub number: usize,
    pub change_id: String,
    pub action: HistoryAction,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HistoryAction {
    Status { from: ReviewStatus, to: ReviewStatus },
    Comment(String),
}

impl HistoryAction {
    pub fn describe(&self) -> String {
        match self {
            HistoryAction::Status { from, to } => format!("{} -> {}", status_label(*from), status_label(*to)),
            HistoryAction::Comment(t) => format!("Comment: {t}"),
        }
    }
}

/// All review events and comments of the listed records, oldest first. Ties
/// keep record order, then status change before comment.
pub fn review_history(result: &ComparisonResult, ctx: &ReportContext) -> Vec<HistoryEntry> {
    let mut out = Vec::new();
    for (n, c) in report_records(result, ctx) {
        for e in &c.review_history {
            out.push(HistoryEntry {
                at_ms: e.at_ms,
                author: e.author.clone(),
                number: n,
                change_id: c.id.clone(),
                action: HistoryAction::Status { from: e.from, to: e.to },
            });
        }
        for m in &c.comments {
            out.push(HistoryEntry {
                at_ms: m.created_at_ms,
                author: m.author.clone(),
                number: n,
                change_id: c.id.clone(),
                action: HistoryAction::Comment(m.text.clone()),
            });
        }
    }
    out.sort_by_key(|h| (h.at_ms, h.number, matches!(h.action, HistoryAction::Comment(_))));
    out
}

/// "2026-12-28 22:10 UTC". Reports state UTC so they read the same everywhere.
pub fn format_utc(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, (rem % 3600) / 60)
}

/// Location of a change in revised-sheet pixels, as printed in every report.
pub fn location(c: &ChangeRecord) -> String {
    let b = c.bounds_revised;
    format!("{:.0}, {:.0} - {:.0}, {:.0}", b.x0, b.y0, b.x1, b.y1)
}

/// "6830 -> 6630" for text evidence, empty otherwise.
pub fn text_change(c: &ChangeRecord) -> String {
    match &c.text {
        Some(t) => format!("{} -> {}", t.before.as_deref().unwrap_or("(none)"), t.after.as_deref().unwrap_or("(none)")),
        None => String::new(),
    }
}


/// Plain-language lines on settings the reviewer changed (manual alignment,
/// ignore areas), shown in every report so a reader knows what was not compared.
pub fn reviewer_settings(result: &ComparisonResult) -> Vec<String> {
    let mut out = Vec::new();
    if result.settings.manual_transform.is_some() {
        out.push("The alignment was set by the reviewer from matching points picked on both sheets, not found automatically.".to_string());
    }
    let n = result.settings.ignore_regions.len();
    if n > 0 {
        out.push(format!(
            "{n} area{} of the sheet {} left out of the comparison by the reviewer (shaded on the sheet); changes inside {} are not reported.",
            if n == 1 { "" } else { "s" },
            if n == 1 { "was" } else { "were" },
            if n == 1 { "it" } else { "them" },
        ));
    }
    let names = |visible: bool| result.settings.layers.iter().filter(|l| l.visible == visible).map(|l| l.name.as_str()).collect::<Vec<_>>();
    let (off, on) = (names(false), names(true));
    if !off.is_empty() {
        out.push(format!("PDF layers turned off by the reviewer, so not compared: {}.", off.join(", ")));
    }
    if !on.is_empty() {
        out.push(format!("PDF layers turned on by the reviewer: {}.", on.join(", ")));
    }
    out
}

/// The reviewer's PDF layer choices in one line, for summaries.
pub fn layer_summary(result: &ComparisonResult) -> String {
    if result.settings.layers.is_empty() {
        return "Each file's own settings".into();
    }
    result.settings.layers.iter().map(|l| format!("{} {}", l.name, if l.visible { "on" } else { "off" })).collect::<Vec<_>>().join(", ")
}
#[cfg(test)]
mod tests;

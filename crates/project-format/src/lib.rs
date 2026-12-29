//! PlanDiff project file (`.plandiff`).
//!
//! A project is one SQLite database holding:
//! - the source documents themselves (embedded bytes, keyed and verified by SHA-256),
//! - every saved comparison: the complete authoritative `ComparisonResult`
//!   (sheet association, registration transform, settings, coverage, change
//!   records, review history and comments, engine and schema versions),
//! - project metadata and report settings.
//!
//! Evidence rasters are not stored: they are recomputed from the embedded
//! sources with the stored settings when a project is reopened. The stored
//! change records and review decisions stay authoritative.
//!
//! Guarantees:
//! - **Atomic save.** A project is written to a temporary file in the target
//!   directory, flushed, verified by reading it back, and only then renamed over
//!   the target. The previous file is kept as `<name>.bak`. A failed or
//!   interrupted save leaves the previous file untouched.
//! - **Corruption detection.** On open: file identity (`application_id`),
//!   SQLite `integrity_check`, a SHA-256 digest per row (sources and
//!   comparisons), and referential checks (every comparison's sources present).
//! - **Versioning.** `user_version` holds the project format version. Older
//!   formats are migrated on open; newer ones are refused without touching the
//!   file. Comparison results with an older result schema are upgraded on load
//!   (new fields take their documented defaults) and reported in the notes.

use plandiff_contracts::{now_ms, sha256_hex, stable_id, ComparisonResult, ReviewStatus, ENGINE_VERSION, SCHEMA_VERSION};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// Current project format version (`PRAGMA user_version`).
pub const FORMAT_VERSION: u32 = 1;
/// Identifies a PlanDiff project among SQLite files (`PRAGMA application_id`, "PLDF").
pub const APPLICATION_ID: i32 = 0x504C_4446;
/// File extension, without the dot.
pub const EXTENSION: &str = "plandiff";
/// Upper bound on a project file we are willing to open (embedded sources included).
pub const MAX_PROJECT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("this file is not a PlanDiff project")]
    NotAProject,
    #[error("this project was saved by a newer version of PlanDiff (project format {found}; this version reads up to {supported}). Update PlanDiff to open it.")]
    NewerFormat { found: u32, supported: u32 },
    #[error("comparison {comparison} was saved with result schema {found}, newer than this version supports ({supported})")]
    NewerResultSchema { comparison: String, found: u32, supported: u32 },
    #[error("the project file is damaged: {0}")]
    Corrupt(String),
    #[error("the project file is too large ({size} bytes; limit {limit})")]
    TooLarge { size: u64, limit: u64 },
    #[error("the project refers to a source document that is not embedded ({0})")]
    MissingSource(String),
    #[error("could not save the project: {0}")]
    Save(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// Project identity and history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub project_id: String,
    pub name: String,
    pub created_at_ms: u64,
    pub modified_at_ms: u64,
    /// Engine version that created the project.
    pub created_with_engine: String,
    /// Engine version that last saved it.
    pub saved_with_engine: String,
}

/// How reports from this project are written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportSettings {
    /// Name shown as the report author (also the default reviewer name).
    #[serde(default)]
    pub author: String,
    /// Include dismissed changes in exported reports.
    #[serde(default = "yes")]
    pub include_dismissed: bool,
    /// Preferred export format ("csv" or "json").
    #[serde(default = "csv")]
    pub default_format: String,
}

fn yes() -> bool {
    true
}
fn csv() -> String {
    "csv".into()
}

impl Default for ReportSettings {
    fn default() -> Self {
        Self { author: String::new(), include_dismissed: true, default_format: csv() }
    }
}

/// A source document embedded in the project.
#[derive(Clone, PartialEq)]
pub struct EmbeddedSource {
    pub sha256: String,
    /// File name at the time it was added (never a full path).
    pub file_name: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for EmbeddedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedSource")
            .field("sha256", &self.sha256)
            .field("file_name", &self.file_name)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl EmbeddedSource {
    pub fn new(file_name: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self { sha256: sha256_hex(&bytes), file_name: file_name.into(), bytes }
    }
}

/// Where [`Project::add_rerun`] put a re-run comparison.
#[derive(Debug, Clone, PartialEq)]
pub enum RerunPlacement {
    /// The earlier comparison had no review decisions or comments and was replaced.
    Replaced,
    /// The earlier comparison was reviewed and is kept; the new one follows it.
    AddedBeside,
    /// These settings were compared before; that saved comparison is returned.
    AlreadyPresent(ComparisonResult),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub meta: ProjectMeta,
    pub report: ReportSettings,
    /// Unique by SHA-256.
    pub sources: Vec<EmbeddedSource>,
    /// In display order. Each result names its sources by SHA-256 and page.
    pub comparisons: Vec<ComparisonResult>,
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        let now = now_ms();
        let name = name.into();
        Self {
            meta: ProjectMeta {
                project_id: stable_id("prj", &[&name, &now.to_string(), &std::process::id().to_string()]),
                name,
                created_at_ms: now,
                modified_at_ms: now,
                created_with_engine: ENGINE_VERSION.to_string(),
                saved_with_engine: ENGINE_VERSION.to_string(),
            },
            report: ReportSettings::default(),
            sources: Vec::new(),
            comparisons: Vec::new(),
        }
    }

    pub fn source(&self, sha256: &str) -> Option<&EmbeddedSource> {
        self.sources.iter().find(|s| s.sha256 == sha256)
    }

    /// Add a source unless one with the same content is already embedded.
    pub fn add_source(&mut self, source: EmbeddedSource) {
        if self.source(&source.sha256).is_none() {
            self.sources.push(source);
        }
    }

    /// Add or replace (by comparison id) a comparison result.
    pub fn upsert_comparison(&mut self, result: ComparisonResult) {
        match self.comparisons.iter_mut().find(|c| c.comparison_id == result.comparison_id) {
            Some(slot) => *slot = result,
            None => self.comparisons.push(result),
        }
    }

    /// Add a comparison made by re-running `previous` with changed settings
    /// (ignore areas, manual alignment). A result with the same id that is
    /// already in the project wins and is returned as saved. Otherwise the new
    /// result replaces `previous` when nobody has reviewed or commented on it,
    /// and is placed right after it when someone has, so review decisions are
    /// never lost or carried onto different records.
    pub fn add_rerun(&mut self, previous: &str, result: ComparisonResult) -> RerunPlacement {
        if let Some(existing) = self.comparisons.iter().find(|c| c.comparison_id == result.comparison_id) {
            return RerunPlacement::AlreadyPresent(existing.clone());
        }
        let reviewed = |c: &ComparisonResult| c.changes.iter().any(|ch| ch.review_status != ReviewStatus::Pending || !ch.comments.is_empty());
        match self.comparisons.iter().position(|c| c.comparison_id == previous) {
            Some(i) if !reviewed(&self.comparisons[i]) => {
                self.comparisons[i] = result;
                self.prune_sources();
                RerunPlacement::Replaced
            }
            Some(i) => {
                self.comparisons.insert(i + 1, result);
                RerunPlacement::AddedBeside
            }
            None => {
                self.comparisons.push(result);
                RerunPlacement::AddedBeside
            }
        }
    }

    /// Remove embedded sources no comparison refers to.
    pub fn prune_sources(&mut self) {
        let used: HashSet<&str> =
            self.comparisons.iter().flat_map(|c| [c.original.sha256.as_str(), c.revised.sha256.as_str()]).collect();
        let keep: Vec<EmbeddedSource> = self.sources.iter().filter(|s| used.contains(s.sha256.as_str())).cloned().collect();
        self.sources = keep;
    }

    /// Every comparison must have both sources embedded with matching content.
    pub fn check_references(&self) -> Result<(), ProjectError> {
        let mut seen = HashSet::new();
        for s in &self.sources {
            if sha256_hex(&s.bytes) != s.sha256 {
                return Err(ProjectError::Corrupt(format!("source {} does not match its checksum", s.file_name)));
            }
            if !seen.insert(s.sha256.as_str()) {
                return Err(ProjectError::Corrupt(format!("source {} is embedded twice", s.file_name)));
            }
        }
        let mut ids = HashSet::new();
        for c in &self.comparisons {
            if !ids.insert(c.comparison_id.as_str()) {
                return Err(ProjectError::Corrupt(format!("comparison {} is stored twice", c.comparison_id)));
            }
            for r in [&c.original, &c.revised] {
                if !seen.contains(r.sha256.as_str()) {
                    return Err(ProjectError::MissingSource(r.file_name.clone()));
                }
            }
        }
        Ok(())
    }
}

/// What happened while opening a project.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OpenReport {
    /// Format version found in the file before migration.
    pub format_version: u32,
    /// True when the in-memory project differs from the file because of a
    /// migration or upgrade; the next save writes the current format.
    pub upgraded: bool,
    /// True when the primary file was damaged and the backup was used.
    pub recovered_from_backup: bool,
    /// Plain-language notes for the user (upgrades, engine differences, recovery).
    pub notes: Vec<String>,
}

const DDL: &str = "
CREATE TABLE meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;
CREATE TABLE sources (
    sha256    TEXT PRIMARY KEY NOT NULL,
    file_name TEXT NOT NULL,
    byte_size INTEGER NOT NULL,
    bytes     BLOB NOT NULL
) STRICT;
CREATE TABLE comparisons (
    comparison_id   TEXT PRIMARY KEY NOT NULL,
    position        INTEGER NOT NULL,
    original_sha256 TEXT NOT NULL REFERENCES sources(sha256),
    original_page   INTEGER NOT NULL,
    revised_sha256  TEXT NOT NULL REFERENCES sources(sha256),
    revised_page    INTEGER NOT NULL,
    schema_version  INTEGER NOT NULL,
    engine_version  TEXT NOT NULL,
    result_json     TEXT NOT NULL,
    result_sha256   TEXT NOT NULL
) STRICT;
";

/// Steps of [`save_with_hook`], for fault-injection tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveStep {
    /// Temporary file written and closed, not yet verified.
    Written,
    /// Temporary file verified, previous file not yet backed up.
    Verified,
    /// Backup taken, temporary file about to replace the target.
    BeforeReplace,
}

fn temp_path(target: &Path) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    target.with_file_name(format!(".{name}.saving-{}-{nonce}", std::process::id()))
}

/// Backup file kept next to a project: `<name>.bak`.
pub fn backup_path(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

fn sync_dir(dir: &Path) {
    // Directory fsync makes the rename durable on Unix; Windows has no equivalent.
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Save atomically. See the crate documentation for the guarantees.
pub fn save(project: &Project, target: &Path) -> Result<(), ProjectError> {
    save_with_hook(project, target, &|_| Ok(()))
}

/// [`save`] with a hook called after each step; an error from the hook aborts
/// the save exactly as a real failure at that point would.
pub fn save_with_hook(
    project: &Project,
    target: &Path,
    hook: &dyn Fn(SaveStep) -> io::Result<()>,
) -> Result<(), ProjectError> {
    project.check_references()?;
    let tmp = temp_path(target);
    let outcome = (|| {
        write_db(project, &tmp)?;
        File::open(&tmp)?.sync_all()?;
        hook(SaveStep::Written)?;
        // Read the file back exactly as a later open would.
        let (back, _) = open_file(&tmp)?;
        if back.comparisons.len() != project.comparisons.len() || back.sources.len() != project.sources.len() {
            return Err(ProjectError::Save("the written file did not read back completely".into()));
        }
        hook(SaveStep::Verified)?;
        if target.exists() {
            let bak = backup_path(target);
            let bak_tmp = temp_path(&bak);
            fs::copy(target, &bak_tmp)?;
            File::open(&bak_tmp)?.sync_all()?;
            fs::rename(&bak_tmp, &bak)?;
        }
        hook(SaveStep::BeforeReplace)?;
        // `rename` replaces the target atomically (MoveFileEx with REPLACE_EXISTING on Windows).
        fs::rename(&tmp, target)?;
        if let Some(dir) = target.parent() {
            sync_dir(if dir.as_os_str().is_empty() { Path::new(".") } else { dir });
        }
        Ok(())
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    outcome
}

fn write_db(project: &Project, path: &Path) -> Result<(), ProjectError> {
    let _ = fs::remove_file(path);
    let mut conn = Connection::open(path)?;
    conn.execute_batch(&format!(
        "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {FORMAT_VERSION}; PRAGMA journal_mode = DELETE; PRAGMA foreign_keys = ON;"
    ))?;
    let tx = conn.transaction()?;
    tx.execute_batch(DDL)?;
    {
        let now = now_ms();
        let mut meta = project.meta.clone();
        meta.modified_at_ms = now.max(meta.modified_at_ms);
        meta.saved_with_engine = ENGINE_VERSION.to_string();
        let meta_json = serde_json::to_string(&meta).map_err(|e| ProjectError::Save(e.to_string()))?;
        let report_json = serde_json::to_string(&project.report).map_err(|e| ProjectError::Save(e.to_string()))?;
        let mut m = tx.prepare("INSERT INTO meta (key, value) VALUES (?1, ?2)")?;
        m.execute(params!["meta", meta_json])?;
        m.execute(params!["meta_sha256", sha256_hex(meta_json.as_bytes())])?;
        m.execute(params!["report_settings", report_json])?;
        m.execute(params!["format_version", FORMAT_VERSION.to_string()])?;
        let mut s = tx.prepare("INSERT INTO sources (sha256, file_name, byte_size, bytes) VALUES (?1, ?2, ?3, ?4)")?;
        for src in &project.sources {
            s.execute(params![src.sha256, src.file_name, src.bytes.len() as i64, src.bytes])?;
        }
        let mut c = tx.prepare(
            "INSERT INTO comparisons (comparison_id, position, original_sha256, original_page, revised_sha256, revised_page,
             schema_version, engine_version, result_json, result_sha256) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for (i, r) in project.comparisons.iter().enumerate() {
            let json = serde_json::to_string(r).map_err(|e| ProjectError::Save(e.to_string()))?;
            c.execute(params![
                r.comparison_id,
                i as i64,
                r.original.sha256,
                r.original.page_index,
                r.revised.sha256,
                r.revised.page_index,
                r.schema_version,
                r.engine_version,
                json,
                sha256_hex(json.as_bytes()),
            ])?;
        }
    }
    tx.commit()?;
    conn.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Open a project. When the file is damaged and a backup exists next to it,
/// the backup is opened instead and the report says so. The damaged file is
/// left in place for the user to keep or discard.
pub fn open(path: &Path) -> Result<(Project, OpenReport), ProjectError> {
    match open_file(path) {
        Ok(r) => Ok(r),
        Err(primary @ (ProjectError::Corrupt(_) | ProjectError::MissingSource(_) | ProjectError::Sqlite(_) | ProjectError::NotAProject)) => {
            let bak = backup_path(path);
            if !bak.is_file() {
                return Err(primary);
            }
            match open_file(&bak) {
                Ok((p, mut rep)) => {
                    rep.recovered_from_backup = true;
                    rep.upgraded = true;
                    rep.notes.insert(
                        0,
                        format!(
                            "The project file was damaged ({primary}). PlanDiff opened the backup from the previous save instead; changes made after that save are not in it. Save to replace the damaged file."
                        ),
                    );
                    Ok((p, rep))
                }
                Err(_) => Err(primary),
            }
        }
        Err(e) => Err(e),
    }
}

/// Open exactly this file (no backup fallback). Read-only: opening never
/// modifies the file, whatever its version.
pub fn open_file(path: &Path) -> Result<(Project, OpenReport), ProjectError> {
    let size = fs::metadata(path)?.len();
    if size > MAX_PROJECT_BYTES {
        return Err(ProjectError::TooLarge { size, limit: MAX_PROJECT_BYTES });
    }
    let mut head = [0u8; 16];
    {
        use std::io::Read;
        let mut f = File::open(path)?;
        if f.read_exact(&mut head).is_err() || &head != b"SQLite format 3\0" {
            return Err(ProjectError::NotAProject);
        }
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| ProjectError::Corrupt(e.to_string()))?;
    // The file is untrusted input: never run schema-defined code.
    conn.execute_batch("PRAGMA trusted_schema = OFF;").map_err(|e| ProjectError::Corrupt(e.to_string()))?;
    let app_id: i32 =
        conn.query_row("PRAGMA application_id", [], |r| r.get(0)).map_err(|e| ProjectError::Corrupt(e.to_string()))?;
    if app_id != APPLICATION_ID {
        return Err(ProjectError::NotAProject);
    }
    let version: u32 =
        conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| ProjectError::Corrupt(e.to_string()))?;
    if version > FORMAT_VERSION {
        return Err(ProjectError::NewerFormat { found: version, supported: FORMAT_VERSION });
    }
    if version == 0 {
        return Err(ProjectError::Corrupt("the format version is missing".into()));
    }
    let check: String =
        conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(|e| ProjectError::Corrupt(e.to_string()))?;
    if check != "ok" {
        return Err(ProjectError::Corrupt(format!("database integrity check failed ({check})")));
    }
    let mut report = OpenReport { format_version: version, ..Default::default() };
    let project = migrations::read(&conn, version, &mut report)?;
    project.check_references()?;
    Ok((project, report))
}

/// Readers for each project format version. Format 1 is the first released
/// format; a future format N adds a `read_vN` and keeps the older readers so
/// every older file still opens (and is written back in the newest format).
mod migrations {
    use super::*;

    pub(super) fn read(conn: &Connection, version: u32, report: &mut OpenReport) -> Result<Project, ProjectError> {
        match version {
            1 => read_v1(conn, report),
            other => Err(ProjectError::NewerFormat { found: other, supported: FORMAT_VERSION }),
        }
    }

    fn corrupt(e: impl std::fmt::Display) -> ProjectError {
        ProjectError::Corrupt(e.to_string())
    }

    fn read_v1(conn: &Connection, report: &mut OpenReport) -> Result<Project, ProjectError> {
        let get = |k: &str| -> Result<Option<String>, ProjectError> {
            conn.query_row("SELECT value FROM meta WHERE key = ?1", [k], |r| r.get(0)).optional().map_err(corrupt)
        };
        let meta_json = get("meta")?.ok_or_else(|| corrupt("project metadata is missing"))?;
        if get("meta_sha256")?.as_deref() != Some(sha256_hex(meta_json.as_bytes()).as_str()) {
            return Err(corrupt("project metadata does not match its checksum"));
        }
        let meta: ProjectMeta = serde_json::from_str(&meta_json).map_err(corrupt)?;
        let report_settings: ReportSettings = match get("report_settings")? {
            Some(j) => serde_json::from_str(&j).map_err(corrupt)?,
            None => ReportSettings::default(),
        };

        let mut sources = Vec::new();
        let mut st = conn.prepare("SELECT sha256, file_name, byte_size, bytes FROM sources ORDER BY rowid").map_err(corrupt)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Vec<u8>>(3)?)))
            .map_err(corrupt)?;
        for row in rows {
            let (sha, name, size, bytes) = row.map_err(corrupt)?;
            if bytes.len() as i64 != size || sha256_hex(&bytes) != sha {
                return Err(corrupt(format!("embedded document {name} does not match its checksum")));
            }
            sources.push(EmbeddedSource { sha256: sha, file_name: name, bytes });
        }

        let mut comparisons = Vec::new();
        let mut st = conn
            .prepare(
                "SELECT comparison_id, original_sha256, original_page, revised_sha256, revised_page, schema_version,
                 result_json, result_sha256 FROM comparisons ORDER BY position",
            )
            .map_err(corrupt)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, u32>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, u32>(4)?,
                    r.get::<_, u32>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .map_err(corrupt)?;
        let mut upgraded_results = 0usize;
        let mut other_engine = 0usize;
        for row in rows {
            let (id, osha, opage, rsha, rpage, schema, json, digest) = row.map_err(corrupt)?;
            if sha256_hex(json.as_bytes()) != digest {
                return Err(corrupt(format!("comparison {id} does not match its checksum")));
            }
            if schema > SCHEMA_VERSION {
                return Err(ProjectError::NewerResultSchema { comparison: id, found: schema, supported: SCHEMA_VERSION });
            }
            let mut result: ComparisonResult = serde_json::from_str(&json).map_err(corrupt)?;
            if result.comparison_id != id
                || result.original.sha256 != osha
                || result.revised.sha256 != rsha
                || result.original.page_index != opage
                || result.revised.page_index != rpage
                || result.schema_version != schema
            {
                return Err(corrupt(format!("comparison {id} disagrees with its index entry")));
            }
            if result.schema_version < SCHEMA_VERSION {
                // Fields added since are filled with their documented defaults by serde.
                result.schema_version = SCHEMA_VERSION;
                upgraded_results += 1;
            }
            if result.engine_version != ENGINE_VERSION {
                other_engine += 1;
            }
            comparisons.push(result);
        }
        if upgraded_results > 0 {
            report.upgraded = true;
            report.notes.push(format!(
                "{upgraded_results} comparison(s) were saved before vector and text comparison existed. Their records and review decisions are unchanged; re-run them to add vector and text evidence."
            ));
        }
        if other_engine > 0 {
            report.notes.push(format!(
                "{other_engine} comparison(s) were made with a different engine version. Saved records and review decisions are shown as saved; re-run a comparison to check it with engine {ENGINE_VERSION}."
            ));
        }
        Ok(Project { meta, report: report_settings, sources, comparisons })
    }
}

#[cfg(test)]
mod tests;

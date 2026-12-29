//! Sheet matching for drawing sets.
//!
//! Each page gets a fingerprint: its sheet number (when the PDF has native
//! text), its words, its paper size and a coarse ink map. Pages of the two
//! sets are scored pairwise and paired by an optimal assignment, so a set
//! that was reordered, or had sheets added or removed, is matched as a whole
//! rather than page by page. Pairs whose evidence is weak or contested are
//! marked for review; nothing is paired below the acceptance threshold.

use plandiff_contracts::SourceFormat;
use plandiff_import::{detect_format, import_page_bytes, inspect_bytes, ImportError, ImportLimits};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod assign;
pub use assign::max_weight_assignment;

/// Ink map size (cells across x down) of the page, longer side across.
pub const GRID_W: usize = 48;
pub const GRID_H: usize = 34;
/// Longer side of the low-resolution render used for fingerprints, in pixels.
const THUMB_PX: f64 = 600.0;
/// Pairs scoring below this are not matched.
pub const ACCEPT: f64 = 0.45;
/// Second pass: whole-sheet appearance needed to pair what the first pass left.
pub const WHOLE_SHEET_ACCEPT: f64 = 0.85;
/// A pair is marked for review when another candidate scores within this margin.
pub const MARGIN: f64 = 0.10;

#[derive(Debug, thiserror::Error)]
pub enum SheetError {
    #[error(transparent)]
    Import(#[from] ImportError),
    #[error("cancelled")]
    Cancelled,
}

/// What a page looks like for matching purposes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetFingerprint {
    pub page_index: u32,
    /// Sheet number found in the native text, for example "A-101".
    pub sheet_id: Option<String>,
    /// Paper size in points (pixels for images), longer side first.
    pub size: (f64, f64),
    pub portrait: bool,
    #[serde(skip)]
    pub words: HashSet<String>,
    pub word_count: usize,
    #[serde(skip)]
    pub ink: Vec<f32>,
}

/// One page of a set, as shown to the reviewer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SheetSummary {
    pub page_index: u32,
    pub sheet_id: Option<String>,
    pub width: f64,
    pub height: f64,
    pub word_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SheetPair {
    pub original_page: u32,
    pub revised_page: u32,
    /// 0 to about 1.3; above `ACCEPT` to be paired.
    pub score: f64,
    /// Plain-language evidence, strongest first.
    pub reasons: Vec<String>,
    /// Weak or contested: the reviewer should confirm the pair.
    pub needs_review: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SetMatch {
    pub original: Vec<SheetSummary>,
    pub revised: Vec<SheetSummary>,
    /// In revised-set order.
    pub pairs: Vec<SheetPair>,
    /// Original sheets with no partner (removed from the set, or not recognised).
    pub unmatched_original: Vec<u32>,
    /// Revised sheets with no partner (new in the set, or not recognised).
    pub unmatched_revised: Vec<u32>,
    pub notes: Vec<String>,
}

/// Fingerprint every page of a document (PDF or image).
pub fn fingerprint_document(
    bytes: &[u8],
    file_name: &str,
    limits: &ImportLimits,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(usize, usize),
) -> Result<Vec<SheetFingerprint>, SheetError> {
    let info = inspect_bytes(bytes, file_name, limits)?;
    let is_pdf = detect_format(bytes) == Some(SourceFormat::Pdf);
    let n = info.pages.len();
    let mut out = Vec::with_capacity(n);
    for (i, page) in info.pages.iter().enumerate() {
        if cancelled() {
            return Err(SheetError::Cancelled);
        }
        progress(i, n);
        // Render small: the longer side about THUMB_PX pixels.
        let longer_in = if is_pdf { page.width.max(page.height) / 72.0 } else { page.width.max(page.height) / page.dpi.unwrap_or(150.0) };
        let dpi = (THUMB_PX / longer_in.max(0.1)).clamp(4.0, 150.0);
        let imported = import_page_bytes(bytes, file_name, page.index, dpi, limits)?;
        let g = &imported.raster;
        let ink = ink_grid(&g.data, g.w, g.h);
        let (words, sheet_id) = if is_pdf && page.text_operations > 0 {
            let content = plandiff_import::extract_page_content(bytes, page.index, dpi, limits)?;
            let tokens = plandiff_text_diff::tokenize(&content.glyphs);
            let words: HashSet<String> = tokens.iter().filter_map(|t| normalize_word(&t.text)).collect();
            let id = sheet_number(&tokens, g.w as f64, g.h as f64);
            (words, id)
        } else {
            (HashSet::new(), None)
        };
        let (w, h) = (page.width, page.height);
        out.push(SheetFingerprint {
            page_index: page.index,
            sheet_id,
            size: (w.max(h), w.min(h)),
            portrait: h > w,
            word_count: words.len(),
            words,
            ink,
        });
    }
    progress(n, n);
    Ok(out)
}

fn normalize_word(s: &str) -> Option<String> {
    let w: String = s.trim().chars().filter(|c| !c.is_whitespace()).flat_map(|c| c.to_uppercase()).collect();
    (w.chars().any(|c| c.is_alphanumeric())).then_some(w)
}

/// A sheet number: one to three letters, an optional separator and digits,
/// optionally a sub-number ("A-101", "S2.01", "M101", "E-3.2"). Grid labels,
/// dimensions and words are excluded by the shape.
pub fn looks_like_sheet_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_uppercase() {
        i += 1;
    }
    if i == 0 || i > 3 {
        return false;
    }
    if i < b.len() && matches!(b[i], b'-' | b'.' | b'_') {
        i += 1;
    }
    let d0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == d0 || i - d0 > 4 {
        return false;
    }
    if i < b.len() && matches!(b[i], b'.' | b'-') {
        i += 1;
        let d1 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == d1 || i - d1 > 3 {
            return false;
        }
    }
    i == b.len()
}

/// Pick the sheet number from a page's words: candidates near the title block
/// (bottom right) and in larger type win. `w` and `h` are the page size in
/// the tokens' units.
pub fn sheet_number(tokens: &[plandiff_text_diff::Token], w: f64, h: f64) -> Option<String> {
    let max_size = tokens.iter().map(|t| t.size).fold(0.0, f64::max).max(1e-6);
    tokens
        .iter()
        .filter_map(|t| {
            let s = normalize_word(&t.text)?;
            if !looks_like_sheet_number(&s) {
                return None;
            }
            let c = t.bbox.center();
            let corner = (c.x / w).clamp(0.0, 1.0) * 0.5 + (c.y / h).clamp(0.0, 1.0) * 0.5;
            Some((corner * 2.0 + t.size / max_size, s))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, s)| s)
}

/// Fraction of dark pixels per cell, landscape orientation.
fn ink_grid(data: &[u8], w: usize, h: usize) -> Vec<f32> {
    let portrait = h > w;
    let mut grid = vec![0f32; GRID_W * GRID_H];
    let mut count = vec![0u32; GRID_W * GRID_H];
    for y in 0..h {
        for x in 0..w {
            // Rotate portrait pages a quarter turn so both orientations share the grid.
            let (u, v, uw, vh) = if portrait { (h - 1 - y, x, h, w) } else { (x, y, w, h) };
            let gx = (u * GRID_W / uw).min(GRID_W - 1);
            let gy = (v * GRID_H / vh).min(GRID_H - 1);
            let k = gy * GRID_W + gx;
            count[k] += 1;
            if data[y * w + x] < 160 {
                grid[k] += 1.0;
            }
        }
    }
    for (g, c) in grid.iter_mut().zip(count) {
        *g /= c.max(1) as f32;
    }
    grid
}

/// Ink map with what every sheet has in common (frame, title block) removed:
/// sharp (fine detail such as outlined sheet numbers) and blurred (robust to a
/// shift of a fraction of a cell).
pub fn distinctive(ink: &[f32], common: &[f32]) -> Distinct {
    let d: Vec<f32> = ink.iter().zip(common).map(|(a, c)| a - c).collect();
    let blurred = blur(&d);
    Distinct { sharp: d, blurred }
}

/// See [`distinctive`].
#[derive(Debug, Clone)]
pub struct Distinct {
    pub sharp: Vec<f32>,
    pub blurred: Vec<f32>,
}

fn blur(d: &[f32]) -> Vec<f32> {
    let k = [1.0f32, 2.0, 1.0];
    let mut out = vec![0f32; GRID_W * GRID_H];
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            let (mut s, mut n) = (0.0, 0.0);
            for (dy, ky) in (-1i32..=1).zip(k) {
                for (dx, kx) in (-1i32..=1).zip(k) {
                    let (x2, y2) = (x as i32 + dx, y as i32 + dy);
                    if x2 >= 0 && y2 >= 0 && (x2 as usize) < GRID_W && (y2 as usize) < GRID_H {
                        s += kx * ky * d[y2 as usize * GRID_W + x2 as usize];
                        n += kx * ky;
                    }
                }
            }
            out[y * GRID_W + x] = s / n;
        }
    }
    out
}

/// Mean of the sharp correlation (shifts up to one cell) and the blurred
/// correlation (shifts up to two cells, about 4 % of the sheet).
fn appearance(a: &Distinct, b: &Distinct) -> f64 {
    0.5 * correlation(&a.sharp, &b.sharp, 1) + 0.5 * correlation(&a.blurred, &b.blurred, 2)
}

/// Pearson correlation of two ink maps, best over shifts up to `reach` cells.
fn correlation(a: &[f32], b: &[f32], reach: i32) -> f64 {
    let mut best = -1.0f64;
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for y in 0..GRID_H as i32 {
                let y2 = y + dy;
                if y2 < 0 || y2 >= GRID_H as i32 {
                    continue;
                }
                for x in 0..GRID_W as i32 {
                    let x2 = x + dx;
                    if x2 < 0 || x2 >= GRID_W as i32 {
                        continue;
                    }
                    let u = a[(y * GRID_W as i32 + x) as usize] as f64;
                    let v = b[(y2 * GRID_W as i32 + x2) as usize] as f64;
                    sa += u;
                    sb += v;
                    saa += u * u;
                    sbb += v * v;
                    sab += u * v;
                    n += 1.0;
                }
            }
            let cov = sab - sa * sb / n;
            let va = saa - sa * sa / n;
            let vb = sbb - sb * sb / n;
            let r = if va > 1e-12 && vb > 1e-12 { cov / (va.sqrt() * vb.sqrt()) } else { 0.0 };
            best = best.max(r);
        }
    }
    best
}

/// Share of words in common (Dice coefficient), when both pages have text.
fn word_overlap(a: &HashSet<String>, b: &HashSet<String>) -> Option<f64> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    Some(2.0 * a.intersection(b).count() as f64 / (a.len() + b.len()) as f64)
}

/// Score of one candidate pair and the evidence behind it.
/// `da` and `db` are the sheets' [`distinctive`] ink maps.
pub fn pair_score(a: &SheetFingerprint, b: &SheetFingerprint, da: &Distinct, db: &Distinct) -> (f64, Vec<String>) {
    let mut reasons = Vec::new();
    let look = appearance(da, db).clamp(0.0, 1.0);
    let text = word_overlap(&a.words, &b.words);
    let mut score = match text {
        Some(t) => 0.45 * look + 0.35 * t,
        None => 0.80 * look,
    };
    match (&a.sheet_id, &b.sheet_id) {
        (Some(x), Some(y)) if x == y => {
            score += 0.35;
            reasons.push(format!("same sheet number {x}"));
        }
        (Some(x), Some(y)) => {
            score -= 0.35;
            reasons.push(format!("different sheet numbers ({x} and {y})"));
        }
        _ => {}
    }
    reasons.push(format!("drawing looks {:.0}% alike", look * 100.0));
    if let Some(t) = text {
        reasons.push(format!("{:.0}% of the words in common", t * 100.0));
    }
    let size_diff = ((a.size.0 - b.size.0).abs() / a.size.0.max(b.size.0)).max((a.size.1 - b.size.1).abs() / a.size.1.max(b.size.1));
    // Images have pixel sizes, so only compare sizes when both are pages of the same kind.
    if size_diff > 0.03 && a.size.0 > 0.0 && b.size.0 > 0.0 && size_diff < 0.9 {
        score -= 0.05;
        reasons.push("different paper sizes".into());
    }
    (score, reasons)
}

/// Per-cell median of the sheets' ink: what they all share. Zero for fewer
/// than three sheets, where a median says nothing about shared content.
pub fn shared_ink(sheets: Vec<&SheetFingerprint>) -> Vec<f32> {
    let mut common = vec![0f32; GRID_W * GRID_H];
    if sheets.len() >= 3 {
        for (k, c) in common.iter_mut().enumerate() {
            let mut v: Vec<f32> = sheets.iter().map(|s| s.ink[k]).collect();
            v.sort_by(f32::total_cmp);
            *c = v[v.len() / 2];
        }
    }
    common
}

/// Pair the sheets of two sets.
pub fn match_sets(original: &[SheetFingerprint], revised: &[SheetFingerprint]) -> SetMatch {
    // What the sheets of a set share (frame, title block, grid), removed per
    // set: a revised set exported with another margin keeps its own frame.
    let both: Vec<&SheetFingerprint> = original.iter().chain(revised).collect();
    let common_o = shared_ink(if original.len() >= 3 { original.iter().collect() } else { both.clone() });
    let common_r = shared_ink(if revised.len() >= 3 { revised.iter().collect() } else { both });
    let dist_o: Vec<Distinct> = original.iter().map(|s| distinctive(&s.ink, &common_o)).collect();
    let dist_r: Vec<Distinct> = revised.iter().map(|s| distinctive(&s.ink, &common_r)).collect();
    let scored: Vec<Vec<(f64, Vec<String>)>> = original
        .iter()
        .zip(&dist_o)
        .map(|(a, da)| revised.iter().zip(&dist_r).map(|(b, db)| pair_score(a, b, da, db)).collect())
        .collect();
    let weights: Vec<Vec<f64>> = scored.iter().map(|row| row.iter().map(|(s, _)| (s - ACCEPT).max(0.0)).collect()).collect();
    let assignment = max_weight_assignment(&weights);

    let mut pairs = Vec::new();
    let mut used_o = HashSet::new();
    let mut used_r = HashSet::new();
    for (i, j) in assignment {
        let (s, reasons) = &scored[i][j];
        if *s < ACCEPT {
            continue;
        }
        // Contested: another candidate in this row or column is nearly as good.
        let row_rival = scored[i].iter().enumerate().filter(|(k, _)| *k != j).map(|(_, x)| x.0).fold(f64::MIN, f64::max);
        let col_rival = scored.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, r)| r[j].0).fold(f64::MIN, f64::max);
        let rival = row_rival.max(col_rival);
        let mut reasons = reasons.clone();
        let contested = rival > s - MARGIN && rival >= ACCEPT;
        if contested {
            reasons.push("another sheet is almost as close a match".into());
        }
        let weak = *s < ACCEPT + 0.15;
        if weak && !contested {
            reasons.push("weak match".into());
        }
        pairs.push(SheetPair {
            original_page: original[i].page_index,
            revised_page: revised[j].page_index,
            score: *s,
            reasons,
            needs_review: contested || weak,
        });
        used_o.insert(i);
        used_r.insert(j);
    }
    // Second pass for what is left: whole-sheet appearance, shared parts kept.
    // Catches look-alike sheets (typical floors) whose distinctive parts are
    // only small marks and that one revision changed; always for review.
    let left_o: Vec<usize> = (0..original.len()).filter(|i| !used_o.contains(i)).collect();
    let left_r: Vec<usize> = (0..revised.len()).filter(|j| !used_r.contains(j)).collect();
    if !left_o.is_empty() && !left_r.is_empty() {
        let zero = vec![0f32; GRID_W * GRID_H];
        let raw_o: Vec<Distinct> = left_o.iter().map(|&i| distinctive(&original[i].ink, &zero)).collect();
        let raw_r: Vec<Distinct> = left_r.iter().map(|&j| distinctive(&revised[j].ink, &zero)).collect();
        let raw: Vec<Vec<f64>> = raw_o.iter().map(|a| raw_r.iter().map(|b| appearance(a, b)).collect()).collect();
        let w: Vec<Vec<f64>> = raw.iter().map(|r| r.iter().map(|v| (v - WHOLE_SHEET_ACCEPT).max(0.0)).collect()).collect();
        for (a, b) in max_weight_assignment(&w) {
            let (i, j) = (left_o[a], left_r[b]);
            let s = raw[a][b];
            if s < WHOLE_SHEET_ACCEPT {
                continue;
            }
            // Different sheet numbers still rule a pair out.
            if let (Some(x), Some(y)) = (&original[i].sheet_id, &revised[j].sheet_id) {
                if x != y {
                    continue;
                }
            }
            pairs.push(SheetPair {
                original_page: original[i].page_index,
                revised_page: revised[j].page_index,
                score: scored[i][j].0.max(ACCEPT),
                reasons: vec![
                    format!("whole sheet looks {:.0}% alike", s * 100.0),
                    "matched only by overall appearance; sheets that look alike (for example typical floors) may be swapped".into(),
                ],
                needs_review: true,
            });
            used_o.insert(i);
            used_r.insert(j);
        }
    }
    pairs.sort_by_key(|p| p.revised_page);

    let mut notes = Vec::new();
    for (name, set) in [("original", original), ("revised", revised)] {
        let mut seen: HashMap<&str, u32> = HashMap::new();
        for s in set {
            if let Some(id) = &s.sheet_id {
                *seen.entry(id.as_str()).or_default() += 1;
            }
        }
        let mut dup: Vec<_> = seen.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| id.to_string()).collect();
        dup.sort();
        if !dup.is_empty() {
            notes.push(format!("The {name} set uses the same sheet number on more than one page: {}.", dup.join(", ")));
        }
        if !set.is_empty() && set.iter().all(|s| s.sheet_id.is_none()) {
            notes.push(format!("No sheet numbers were found in the {name} set (scanned or outlined text); sheets were matched by appearance{}.", if set.iter().any(|s| s.word_count > 0) { " and words" } else { "" }));
        }
    }
    let summary = |s: &SheetFingerprint| SheetSummary {
        page_index: s.page_index,
        sheet_id: s.sheet_id.clone(),
        width: if s.portrait { s.size.1 } else { s.size.0 },
        height: if s.portrait { s.size.0 } else { s.size.1 },
        word_count: s.word_count,
    };
    SetMatch {
        original: original.iter().map(summary).collect(),
        revised: revised.iter().map(summary).collect(),
        pairs,
        unmatched_original: (0..original.len()).filter(|i| !used_o.contains(i)).map(|i| original[i].page_index).collect(),
        unmatched_revised: (0..revised.len()).filter(|j| !used_r.contains(j)).map(|j| revised[j].page_index).collect(),
        notes,
    }
}

#[cfg(test)]
mod tests;

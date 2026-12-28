//! Text comparison on native PDF text (see `docs/COMPARISON_SPECIFICATION.md`).
//!
//! Glyphs are grouped into tokens (strings on one baseline without large gaps),
//! original tokens are mapped into the revised frame with the registration
//! transform, and tokens are matched by location. A token whose text differs
//! from the token at the same place is a text change; numeric tokens become
//! dimension-annotation changes. Strings are compared verbatim apart from
//! whitespace runs, so decimal points, signs, units and symbols are preserved.

use plandiff_contracts::{Rect, SimilarityTransform};
use plandiff_import::TextGlyph;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub text: String,
    pub bbox: Rect,
    pub size: f64,
    pub angle: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextDiffKind {
    Changed,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextDiff {
    pub kind: TextDiffKind,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Bounds in the revised frame (union of both tokens).
    pub bounds: Rect,
    pub numeric: bool,
}

fn norm_angle(a: f64) -> f64 {
    let mut a = a % std::f64::consts::TAU;
    if a < 0.0 {
        a += std::f64::consts::TAU;
    }
    a
}

/// Group glyphs into tokens: same run, same baseline direction, small gaps.
/// Spaces end a token.
pub fn tokenize(glyphs: &[TextGlyph]) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut cur: Option<(Token, &TextGlyph)> = None;
    let flush = |cur: &mut Option<(Token, &TextGlyph)>, out: &mut Vec<Token>| {
        if let Some((t, _)) = cur.take() {
            if !t.text.trim().is_empty() {
                out.push(Token { text: t.text.trim().to_string(), ..t });
            }
        }
    };
    for g in glyphs {
        if g.text.chars().all(char::is_whitespace) {
            flush(&mut cur, &mut out);
            continue;
        }
        let joins = match &cur {
            Some((t, last)) => {
                let same_dir = (norm_angle(g.angle) - norm_angle(t.angle)).abs() < 0.05;
                let (c, s) = (t.angle.cos(), t.angle.sin());
                // Offsets of this glyph's origin from the last glyph's origin,
                // along and across the baseline.
                let dx = g.origin.x - last.origin.x;
                let dy = g.origin.y - last.origin.y;
                let along = dx * c + dy * s;
                let across = -dx * s + dy * c;
                let em = t.size.max(1e-6);
                same_dir && (g.size - t.size).abs() < 0.2 * em && across.abs() < 0.3 * em && along > -0.1 * em && along < 1.6 * em
                    && (g.run == last.run || along < 1.2 * em)
            }
            None => false,
        };
        if joins {
            let (t, last) = cur.as_mut().expect("joined");
            t.text.push_str(&g.text);
            t.bbox = t.bbox.union(&g.bbox);
            *last = g;
        } else {
            flush(&mut cur, &mut out);
            cur = Some((Token { text: g.text.clone(), bbox: g.bbox, size: g.size, angle: g.angle }, g));
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// True for numeric annotations: digits with optional sign, decimal point,
/// separators, fractions, feet/inch marks or common unit suffixes.
pub fn is_numeric(s: &str) -> bool {
    let t = s.trim();
    let digits = t.chars().filter(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let units = ["mm", "cm", "m", "MM", "CM", "M", "in", "ft", "°", "%"];
    let core = units.iter().fold(t.to_string(), |acc, u| acc.trim_end_matches(u).to_string());
    core.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+' | '±' | '/' | '\'' | '"' | ' ' | 'x' | '×'))
}

fn compact(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn overlap(a: &Rect, b: &Rect) -> f64 {
    a.intersection(b).map(|r| r.area()).unwrap_or(0.0) / a.area().min(b.area()).max(1e-9)
}

/// Compare tokens. `original` tokens are mapped into the revised frame with `t`.
pub fn diff(original: &[Token], revised: &[Token], t: &SimilarityTransform) -> Vec<TextDiff> {
    let mapped: Vec<Token> = original
        .iter()
        .map(|o| Token { bbox: t.apply_rect_bbox(&o.bbox), size: o.size * t.scale(), angle: o.angle + t.rotation_rad(), text: o.text.clone() })
        .collect();
    let mut used_a = vec![false; mapped.len()];
    let mut used_b = vec![false; revised.len()];
    // Pass 1: identical text at the same place (within half an em) is unchanged.
    for (i, a) in mapped.iter().enumerate() {
        let tol = 0.5 * a.size;
        if let Some(j) = revised.iter().enumerate().position(|(j, b)| {
            !used_b[j] && compact(&a.text) == compact(&b.text) && a.bbox.center().distance(&b.bbox.center()) <= tol
        }) {
            used_a[i] = true;
            used_b[j] = true;
        }
    }
    let mut out = Vec::new();
    // Pass 2: different text occupying the same place is a change.
    for (i, a) in mapped.iter().enumerate() {
        if used_a[i] {
            continue;
        }
        let best = revised
            .iter()
            .enumerate()
            .filter(|(j, b)| !used_b[*j] && overlap(&a.bbox, &b.bbox) > 0.3 && (b.size - a.size).abs() < 0.35 * a.size)
            .max_by(|x, y| overlap(&a.bbox, &x.1.bbox).total_cmp(&overlap(&a.bbox, &y.1.bbox)));
        if let Some((j, b)) = best {
            used_a[i] = true;
            used_b[j] = true;
            out.push(TextDiff {
                kind: TextDiffKind::Changed,
                before: Some(a.text.clone()),
                after: Some(b.text.clone()),
                bounds: a.bbox.union(&b.bbox),
                numeric: is_numeric(&a.text) && is_numeric(&b.text),
            });
        }
    }
    for (i, a) in mapped.iter().enumerate() {
        if !used_a[i] {
            out.push(TextDiff { kind: TextDiffKind::Removed, before: Some(a.text.clone()), after: None, bounds: a.bbox, numeric: is_numeric(&a.text) });
        }
    }
    for (j, b) in revised.iter().enumerate() {
        if !used_b[j] {
            out.push(TextDiff { kind: TextDiffKind::Added, before: None, after: Some(b.text.clone()), bounds: b.bbox, numeric: is_numeric(&b.text) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use plandiff_contracts::Point;

    fn glyphs(s: &str, x: f64, y: f64, size: f64, run: u32) -> Vec<TextGlyph> {
        s.chars()
            .enumerate()
            .map(|(i, c)| {
                let ox = x + i as f64 * 0.556 * size;
                TextGlyph {
                    text: c.to_string(),
                    origin: Point::new(ox, y),
                    bbox: Rect::new(ox, y - 0.72 * size, ox + 0.556 * size, y + 0.2 * size),
                    size,
                    angle: 0.0,
                    run,
                }
            })
            .collect()
    }

    #[test]
    fn tokenizes_words_and_keeps_symbols() {
        let mut g = glyphs("EL +3.150", 10.0, 50.0, 20.0, 1);
        g.extend(glyphs("1:100", 400.0, 50.0, 20.0, 2));
        let t: Vec<String> = tokenize(&g).into_iter().map(|t| t.text).collect();
        assert_eq!(t, vec!["EL", "+3.150", "1:100"]);
    }

    #[test]
    fn detects_numeric_change_and_preserves_values() {
        let a = tokenize(&glyphs("6830", 100.0, 100.0, 18.0, 1));
        let b = tokenize(&glyphs("6630", 100.0, 100.0, 18.0, 1));
        let d = diff(&a, &b, &SimilarityTransform::IDENTITY);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].kind, TextDiffKind::Changed);
        assert_eq!(d[0].before.as_deref(), Some("6830"));
        assert_eq!(d[0].after.as_deref(), Some("6630"));
        assert!(d[0].numeric);
    }

    #[test]
    fn sign_and_decimal_are_meaningful() {
        for (x, y) in [("-0.150", "0.150"), ("2.50", "250"), ("3.5", "3,5")] {
            let d = diff(&tokenize(&glyphs(x, 0.0, 30.0, 12.0, 1)), &tokenize(&glyphs(y, 0.0, 30.0, 12.0, 1)), &SimilarityTransform::IDENTITY);
            assert_eq!(d.len(), 1, "{x} vs {y}");
        }
    }

    #[test]
    fn unchanged_text_after_transform_is_silent() {
        let a = tokenize(&glyphs("KITCHEN", 100.0, 100.0, 18.0, 1));
        let t = SimilarityTransform::from_params(1.5, 0.0, 10.0, -4.0);
        let b = tokenize(&glyphs("KITCHEN", 160.0, 146.0, 27.0, 1));
        assert!(diff(&a, &b, &t).is_empty());
    }

    #[test]
    fn added_and_removed() {
        let a = tokenize(&glyphs("NOTE 1", 0.0, 20.0, 10.0, 1));
        let b = tokenize(&glyphs("NOTE 1", 0.0, 20.0, 10.0, 1).into_iter().chain(glyphs("NEW", 300.0, 300.0, 10.0, 2)).collect::<Vec<_>>());
        let d = diff(&a, &b, &SimilarityTransform::IDENTITY);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].kind, TextDiffKind::Added);
        assert!(!is_numeric("NEW") && is_numeric("2400mm") && is_numeric("-0.150") && is_numeric("12'-6\""));
    }
}

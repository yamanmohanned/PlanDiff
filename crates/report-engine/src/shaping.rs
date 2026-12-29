//! Text for the PDF report: an embedded font (DejaVu Sans, regular and bold,
//! covering Latin, Greek, Cyrillic, Arabic and Hebrew), bidirectional
//! reordering (Unicode Bidirectional Algorithm) and OpenType shaping
//! (rustybuzz), so Arabic prints with joined letter forms, lam-alef
//! ligatures and right-to-left order.

use rustybuzz::ttf_parser::Tag;
use rustybuzz::{Direction, Face, Feature, UnicodeBuffer};
use std::sync::OnceLock;
use unicode_bidi::BidiInfo;

pub const REGULAR_TTF: &[u8] = include_bytes!("../fonts/DejaVuSans.ttf");
pub const BOLD_TTF: &[u8] = include_bytes!("../fonts/DejaVuSans-Bold.ttf");

pub struct Font {
    pub data: &'static [u8],
    pub face: Face<'static>,
    pub upem: f32,
    pub postscript_name: &'static str,
}

fn load(data: &'static [u8], name: &'static str) -> Font {
    let face = Face::from_slice(data, 0).expect("bundled font parses");
    let upem = face.units_per_em() as f32;
    Font { data, face, upem, postscript_name: name }
}

pub fn font(bold: bool) -> &'static Font {
    static REG: OnceLock<Font> = OnceLock::new();
    static BLD: OnceLock<Font> = OnceLock::new();
    if bold {
        BLD.get_or_init(|| load(BOLD_TTF, "DejaVuSans-Bold"))
    } else {
        REG.get_or_init(|| load(REGULAR_TTF, "DejaVuSans"))
    }
}

/// One positioned glyph, in visual (left-to-right) order.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    /// Glyph id in the original font.
    pub gid: u16,
    /// Advance and offsets in font units.
    pub advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
    /// The characters this glyph stands for (empty for the second and later
    /// glyphs of a cluster). Used for the PDF's text extraction map.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapedLine {
    pub glyphs: Vec<Glyph>,
    /// Paragraph direction: right-to-left text is right-aligned in its cell.
    pub rtl: bool,
    /// Characters the font has no glyph for (printed as empty boxes).
    pub missing: usize,
}

impl ShapedLine {
    pub fn width(&self, size: f32, bold: bool) -> f32 {
        self.glyphs.iter().map(|g| g.advance).sum::<i32>() as f32 / font(bold).upem * size
    }
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Control characters become spaces; the report prints single lines.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Bidi reordering + shaping of one line.
pub fn shape(text: &str, bold: bool) -> ShapedLine {
    let text = clean(text);
    let f = font(bold);
    if text.is_empty() {
        return ShapedLine { glyphs: Vec::new(), rtl: false, missing: 0 };
    }
    // Paragraph direction from the first strong character, also inside
    // isolates: a line that starts with an Arabic name or comment reads
    // right to left, one that starts with a Latin label left to right.
    let first_rtl = text.chars().find_map(|c| match unicode_bidi::bidi_class(c) {
        unicode_bidi::BidiClass::L => Some(false),
        unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL => Some(true),
        _ => None,
    });
    let level = if first_rtl == Some(true) { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
    let info = BidiInfo::new(&text, Some(level));
    let para = &info.paragraphs[0];
    let rtl = para.level.is_rtl();
    let (levels, runs) = info.visual_runs(para, para.range.clone());
    // Optional ligatures off: Latin ids and labels must read back letter for
    // letter. Arabic required ligatures (rlig) and joining forms stay on.
    let features = [
        Feature::new(Tag::from_bytes(b"liga"), 0, ..),
        Feature::new(Tag::from_bytes(b"clig"), 0, ..),
        Feature::new(Tag::from_bytes(b"dlig"), 0, ..),
    ];
    let mut glyphs = Vec::new();
    let mut missing = 0;
    for run in runs {
        let sub = &text[run.clone()];
        let mut buf = UnicodeBuffer::new();
        buf.push_str(sub);
        buf.set_direction(if levels[run.start].is_rtl() { Direction::RightToLeft } else { Direction::LeftToRight });
        buf.guess_segment_properties();
        let out = rustybuzz::shape(&f.face, &features, buf);
        let infos = out.glyph_infos();
        let pos = out.glyph_positions();
        let rtl_run = levels[run.start].is_rtl();
        let mut clusters: Vec<usize> = infos.iter().map(|g| g.cluster as usize).collect();
        clusters.sort_unstable();
        clusters.dedup();
        // Characters of each cluster, shared out among its glyphs: a glyph that
        // is the font's own glyph for a character (an unchanged letter or a
        // mark) takes that character; the rest go to the remaining glyph (a
        // joined form or a ligature). Text extractors read right-to-left text
        // in visual order and reverse it, so a ligature's characters are stored
        // reversed in right-to-left runs.
        let mut texts: Vec<String> = vec![String::new(); infos.len()];
        for &c in &clusters {
            let end = clusters.iter().find(|&&x| x > c).copied().unwrap_or(sub.len());
            let members: Vec<usize> = (0..infos.len()).filter(|&i| infos[i].cluster as usize == c).collect();
            let mut chars: Vec<char> = sub[c..end].chars().collect();
            let mut open: Vec<usize> = Vec::new();
            for &i in &members {
                let gid = infos[i].glyph_id as u16;
                match chars.iter().position(|&ch| f.face.glyph_index(ch).map(|g| g.0) == Some(gid)) {
                    Some(k) if members.len() > 1 => texts[i] = chars.remove(k).to_string(),
                    _ => open.push(i),
                }
            }
            if !chars.is_empty() {
                let target = open.first().copied().unwrap_or(members[0]);
                let mut rest: String = chars.iter().collect();
                if rtl_run && chars.len() > 1 {
                    rest = chars.iter().rev().collect();
                }
                texts[target].push_str(&rest);
            }
        }
        for ((gi, gp), text) in infos.iter().zip(pos).zip(texts) {
            // Bidi controls only steer the order; they print nothing.
            if !text.is_empty() && text.chars().all(is_bidi_control) {
                if gp.x_advance == 0 {
                    continue;
                }
            }
            if gi.glyph_id == 0 && !text.trim().is_empty() {
                missing += text.chars().count();
            }
            glyphs.push(Glyph {
                gid: gi.glyph_id as u16,
                advance: gp.x_advance,
                x_offset: gp.x_offset,
                y_offset: gp.y_offset,
                text,
            });
        }
    }
    ShapedLine { glyphs, rtl, missing }
}

pub fn width(text: &str, size: f32, bold: bool) -> f32 {
    shape(text, bold).width(size, bold)
}

/// Split logical text into lines no wider than `max` points, breaking at
/// spaces where possible, at most `max_lines` lines; the last line ends in
/// "..." when text was cut. Lines are in logical order (shape each one).
pub fn wrap(text: &str, size: f32, bold: bool, max: f32, max_lines: usize) -> Vec<String> {
    let text = clean(text);
    let mut lines: Vec<String> = Vec::new();
    let mut rest = text.trim().to_string();
    let fits = |s: &str| width(s, size, bold) <= max;
    while !rest.is_empty() && lines.len() < max_lines {
        if fits(&rest) {
            lines.push(std::mem::take(&mut rest));
            break;
        }
        // Longest prefix (in chars) that fits, by binary search.
        let chars: Vec<(usize, char)> = rest.char_indices().collect();
        let (mut lo, mut hi) = (1usize, chars.len());
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let end = chars.get(mid).map(|c| c.0).unwrap_or(rest.len());
            if fits(&rest[..end]) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let n = lo.max(1);
        let end = chars.get(n).map(|c| c.0).unwrap_or(rest.len());
        // Prefer breaking at the last space inside the prefix.
        let cut = rest[..end].rfind(' ').filter(|&p| p > 0).map(|p| p + 1).unwrap_or(end);
        lines.push(rest[..cut].trim_end().to_string());
        rest = rest[cut..].trim_start().to_string();
    }
    if !rest.is_empty() {
        if let Some(last) = lines.last_mut() {
            while !last.is_empty() && !fits(&format!("{last}...")) {
                last.pop();
            }
            last.push_str("...");
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_is_joined_and_right_to_left() {
        // "مرحبا" (hello): 5 letters, joined forms, right-to-left.
        let s = shape("مرحبا", false);
        assert!(s.rtl);
        assert_eq!(s.missing, 0);
        assert_eq!(s.glyphs.len(), 5);
        // Visual order is reversed: the leftmost glyph is the last letter (alef).
        assert_eq!(s.glyphs[0].text, "ا");
        assert_eq!(s.glyphs[4].text, "م");
        // Joining changes the glyphs: the isolated meem differs from the initial meem.
        let isolated = shape("م", false).glyphs[0].gid;
        assert_ne!(s.glyphs[4].gid, isolated, "initial form expected");
    }

    #[test]
    fn lam_alef_becomes_one_glyph_and_keeps_both_letters() {
        let s = shape("لا", false);
        assert_eq!(s.glyphs.len(), 1, "{:?}", s.glyphs);
        // Stored reversed: extractors reverse right-to-left text back to "لا".
        assert_eq!(s.glyphs[0].text, "ال");
    }

    #[test]
    fn mixed_text_keeps_latin_and_numbers_left_to_right() {
        // An Arabic sentence with a dimension inside: the number reads 6830, not 0386.
        let s = shape("المقاس 6830 مم", false);
        assert!(s.rtl);
        let visual: String = s.glyphs.iter().map(|g| g.text.as_str()).collect();
        assert!(visual.contains("6830"), "{visual}");
        // A Latin line stays left-to-right, letter for letter (no ligatures).
        let l = shape("chg-1fa9 office fit", false);
        assert!(!l.rtl);
        assert_eq!(l.glyphs.iter().map(|g| g.text.as_str()).collect::<String>(), "chg-1fa9 office fit");
    }

    #[test]
    fn marks_keep_their_own_character() {
        // Noon with damma: two glyphs, each standing for one character.
        let s = shape("نُقل", false);
        let all: String = s.glyphs.iter().map(|g| g.text.as_str()).collect();
        assert_eq!(all.chars().count(), 4, "{:?}", s.glyphs);
        assert!(s.glyphs.iter().any(|g| g.text == "\u{64f}"), "{:?}", s.glyphs);
    }

    #[test]
    fn isolated_arabic_keeps_its_punctuation_inside_a_latin_label() {
        let s = shape("Comment: \u{2068}تم الإلغاء.\u{2069}", false);
        assert!(!s.rtl);
        assert_eq!(s.missing, 0);
        assert!(s.glyphs.iter().all(|g| !g.text.chars().any(is_bidi_control)), "controls print nothing");
        // The full stop ends the Arabic sentence: visually it sits left of its first word.
        let visual: String = s.glyphs.iter().map(|g| g.text.as_str()).collect();
        let stop = visual.find('.').unwrap();
        assert!(stop > visual.find(':').unwrap() && visual.ends_with('ت'), "{visual}");
    }

    #[test]
    fn a_line_starting_with_an_arabic_name_reads_right_to_left() {
        let s = shape("\u{2068}م. رنا\u{2069}: \u{2068}تم.\u{2069}", false);
        assert!(s.rtl);
        // Visual order, right to left: name, colon, comment, so the name's first
        // letter is the rightmost glyph and the comment's full stop the leftmost.
        assert_eq!(s.glyphs.last().unwrap().text, "م");
        assert_eq!(s.glyphs.first().unwrap().text, ".");
    }

    #[test]
    fn unsupported_characters_are_counted() {
        let s = shape("漢字 ok", false);
        assert_eq!(s.missing, 2);
    }

    #[test]
    fn wrapping_respects_width_and_cuts_with_ellipsis() {
        let lines = wrap("alpha beta gamma delta epsilon zeta", 10.0, false, 70.0, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with("..."));
        assert!(lines.iter().all(|l| width(l, 10.0, false) <= 70.0), "{lines:?}");
        let ar = wrap("يرجى التأكد من المقاس قبل الإصدار النهائي للمخطط", 10.0, false, 90.0, 5);
        assert!(ar.len() >= 2 && ar.iter().all(|l| width(l, 10.0, false) <= 90.0), "{ar:?}");
        assert_eq!(ar.join(" "), "يرجى التأكد من المقاس قبل الإصدار النهائي للمخطط");
    }
}
#[cfg(test)]
mod coverage {
    /// Scripts the report font must cover (Arabic, Persian letters, Hebrew,
    /// Cyrillic, Greek, drawing symbols).
    #[test]
    fn covered_scripts_have_glyphs() {
        for s in ["مرحبا بالمهندس", "پچژگکی", "שלום", "Привет", "αβγΩ", "±⌀°²³µ×÷–—“”…€"] {
            assert_eq!(super::shape(s, false).missing, 0, "{s}");
            assert_eq!(super::shape(s, true).missing, 0, "{s} (bold)");
        }
    }
}

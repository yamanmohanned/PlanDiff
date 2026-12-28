//! Text for the PDF report: WinAnsi encoding for the standard Helvetica fonts
//! and their advance widths (Adobe AFM, 1/1000 em).

/// Encode to WinAnsi. Characters outside WinAnsi become `?` and are counted,
/// so the report can say that some text could not be shown.
pub fn win_ansi(s: &str, replaced: &mut usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let b = match ch {
            '\t' | '\n' | '\r' => Some(b' '),
            ' '..='~' => Some(ch as u8),
            '\u{a0}'..='\u{ff}' => Some(ch as u32 as u8),
            '€' => Some(0x80),
            '‚' => Some(0x82),
            '„' => Some(0x84),
            '…' => Some(0x85),
            '‘' => Some(0x91),
            '’' => Some(0x92),
            '“' => Some(0x93),
            '”' => Some(0x94),
            '•' => Some(0x95),
            '–' => Some(0x96),
            '—' => Some(0x97),
            '™' => Some(0x99),
            '→' => {
                out.extend_from_slice(b"->");
                None
            }
            _ => {
                *replaced += 1;
                Some(b'?')
            }
        };
        if let Some(b) = b {
            out.push(b);
        }
    }
    out
}

/// The text a WinAnsi string reads back as (what a PDF text extractor returns).
pub fn decoded(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80 => '€',
            0x82 => '‚',
            0x84 => '„',
            0x85 => '…',
            0x91 => '‘',
            0x92 => '’',
            0x93 => '“',
            0x94 => '”',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            0x99 => '™',
            b => b as char,
        })
        .collect()
}

const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, // space../
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // 0-9
    278, 278, 584, 584, 584, 556, 1015, // :;<=>?@
    667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667,
    944, 667, 667, 611, // A-Z
    278, 278, 278, 469, 556, 333, // [\]^_`
    556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500,
    722, 500, 500, 500, // a-z
    334, 260, 334, 584, // {|}~
];

/// Width of WinAnsi bytes in points. Bold is approximated as 5% wider, which
/// only affects wrapping (never what is printed).
pub fn width(bytes: &[u8], size: f32, bold: bool) -> f32 {
    let units: u32 = bytes
        .iter()
        .map(|&b| if (32..127).contains(&b) { HELVETICA[(b - 32) as usize] as u32 } else { 556 })
        .sum();
    units as f32 / 1000.0 * size * if bold { 1.05 } else { 1.0 }
}

/// Split `bytes` into lines no wider than `max` points, breaking at spaces
/// where possible, at most `max_lines` lines (the last ends in "..." when cut).
pub fn wrap(bytes: &[u8], size: f32, bold: bool, max: f32, max_lines: usize) -> Vec<Vec<u8>> {
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut rest: &[u8] = bytes;
    while !rest.is_empty() && lines.len() < max_lines {
        if width(rest, size, bold) <= max {
            lines.push(rest.to_vec());
            rest = &[];
            break;
        }
        // Longest prefix that fits.
        let mut n = 0;
        while n < rest.len() && width(&rest[..n + 1], size, bold) <= max {
            n += 1;
        }
        let n = n.max(1);
        let cut = rest[..n].iter().rposition(|&b| b == b' ').filter(|&p| p > 0).map(|p| p + 1).unwrap_or(n);
        let mut line = rest[..cut].to_vec();
        while line.last() == Some(&b' ') {
            line.pop();
        }
        lines.push(line);
        rest = &rest[cut..];
        while rest.first() == Some(&b' ') {
            rest = &rest[1..];
        }
    }
    if !rest.is_empty() {
        if let Some(last) = lines.last_mut() {
            while !last.is_empty() && width(&[last.as_slice(), b"..."].concat(), size, bold) > max {
                last.pop();
            }
            last.extend_from_slice(b"...");
        }
    }
    lines
}

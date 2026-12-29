//! PDF layers (optional content groups).
//!
//! Layers are listed by name, and a page is rendered with chosen layers
//! turned on or off by appending an incremental update to a copy of the file:
//! a new catalog that points to a new optional-content configuration. The
//! original bytes are never changed and remain the document's identity
//! (SHA-256); only the rendering input differs.

use crate::ImportError;
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object};
use hayro::hayro_syntax::Pdf;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

/// One layer of a PDF, as the file declares it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdfLayer {
    pub name: String,
    /// Shown when the file is opened (the file's default configuration).
    pub visible_by_default: bool,
}

pub use plandiff_contracts::LayerChoice;

/// Most layers a file may declare for layer control to be offered.
pub const MAX_LAYERS: usize = 2000;

struct Ocg {
    id: (u32, i32),
    name: String,
    on: bool,
}

fn load(bytes: &[u8]) -> Result<Pdf, ImportError> {
    Pdf::new(bytes.to_vec()).map_err(|_| ImportError::Malformed("the PDF could not be read".into()))
}

/// Decode a PDF text string (UTF-16BE with a byte-order mark, UTF-8 with a
/// mark, or PDFDocEncoding approximated as Latin-1).
fn text_string(b: &[u8]) -> String {
    if b.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    b.iter().map(|&c| c as char).collect()
}

fn ocgs(pdf: &Pdf) -> Vec<Ocg> {
    let xref = pdf.xref();
    let Some(catalog) = xref.get::<Dict<'_>>(xref.root_id()) else { return Vec::new() };
    let Some(props) = catalog.get::<Dict<'_>>("OCProperties") else { return Vec::new() };
    let Some(list) = props.get::<Array<'_>>("OCGs") else { return Vec::new() };
    let config = props.get::<Dict<'_>>("D");
    let base_off = config.as_ref().and_then(|d| d.get::<Name<'_>>("BaseState")).is_some_and(|n| &*n == b"OFF");
    let ids_of = |key: &str| -> Vec<(u32, i32)> {
        config
            .as_ref()
            .and_then(|d| d.get::<Array<'_>>(key))
            .map(|a| a.raw_iter().filter_map(|i| i.as_obj_ref()).map(|r| (r.obj_number, r.gen_number)).collect())
            .unwrap_or_default()
    };
    let (on, off) = (ids_of("ON"), ids_of("OFF"));
    let mut out = Vec::new();
    for item in list.raw_iter().take(MAX_LAYERS) {
        let Some(r) = item.as_obj_ref() else { continue };
        let id = (r.obj_number, r.gen_number);
        let Some(d) = xref.get::<Dict<'_>>(r.into()) else { continue };
        let name = d
            .get::<hayro::hayro_syntax::object::String<'_>>("Name")
            .map(|s| text_string(s.as_bytes()))
            .unwrap_or_else(|| format!("Layer {}", r.obj_number));
        let visible = if off.contains(&id) { false } else if on.contains(&id) { true } else { !base_off };
        out.push(Ocg { id, name: name.trim().to_string(), on: visible });
    }
    out
}

/// The layers a PDF declares, in the file's order; empty for files without layers.
pub fn list_layers(bytes: &[u8]) -> Result<Vec<PdfLayer>, ImportError> {
    let pdf = load(bytes)?;
    Ok(ocgs(&pdf).into_iter().map(|o| PdfLayer { name: o.name, visible_by_default: o.on }).collect())
}

/// Bytes to render with the reviewer's layer choices applied. Layers are
/// matched by name; a choice for a name the file does not have is ignored.
/// Returns the input unchanged when no choice alters the file's defaults.
pub fn apply_layer_choices<'a>(bytes: &'a [u8], choices: &[LayerChoice]) -> Result<Cow<'a, [u8]>, ImportError> {
    if choices.is_empty() {
        return Ok(Cow::Borrowed(bytes));
    }
    let pdf = load(bytes)?;
    let layers = ocgs(&pdf);
    let wanted: HashMap<&str, bool> = choices.iter().map(|c| (c.name.trim(), c.visible)).collect();
    let state = |o: &Ocg| wanted.get(o.name.as_str()).copied().unwrap_or(o.on);
    if layers.iter().all(|o| state(o) == o.on) {
        return Ok(Cow::Borrowed(bytes));
    }
    if find(bytes, b"/Encrypt").is_some() {
        return Err(ImportError::Malformed("layers cannot be changed in an encrypted PDF".into()));
    }
    let xref = pdf.xref();
    let root = xref.root_id();
    let catalog = xref.get::<Dict<'_>>(root).ok_or_else(|| ImportError::Malformed("the PDF has no catalog".into()))?;

    // A fresh object number past every object in the file.
    let new_num = max_object_number(bytes).max(pdf.len() as u32) + 1;
    let prev = last_startxref(bytes).ok_or_else(|| ImportError::Malformed("the PDF has no cross-reference section".into()))?;

    let mut cat = String::from("<<");
    for (key, value) in catalog.entries() {
        if &*key == b"OCProperties" {
            continue;
        }
        cat.push(' ');
        write_name(&mut cat, &key);
        cat.push(' ');
        write_value(&mut cat, &value)?;
    }
    let _ = write!(cat, " /OCProperties {new_num} 0 R >>");

    let refs = |pred: &dyn Fn(&Ocg) -> bool| layers.iter().filter(|o| pred(o)).map(|o| format!("{} {} R", o.id.0, o.id.1)).collect::<Vec<_>>().join(" ");
    let props = format!(
        "<< /OCGs [{}] /D << /Name (PlanDiff review) /BaseState /ON /ON [{}] /OFF [{}] >> >>",
        refs(&|_| true),
        refs(&|o| state(o)),
        refs(&|o| !state(o))
    );

    let mut out = bytes.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let cat_off = out.len();
    out.extend(format!("{} {} obj\n{}\nendobj\n", root.obj_number, root.gen_number, cat).as_bytes());
    let props_off = out.len();
    out.extend(format!("{new_num} 0 obj\n{props}\nendobj\n").as_bytes());
    let xref_off = out.len();
    let mut x = String::from("xref\n0 1\n0000000000 65535 f \n");
    let _ = write!(x, "{} 1\n{:010} {:05} n \n", root.obj_number, cat_off, root.gen_number.max(0));
    let _ = write!(x, "{new_num} 1\n{props_off:010} 00000 n \n");
    let _ = write!(
        x,
        "trailer\n<< /Size {} /Root {} {} R /Prev {prev} >>\nstartxref\n{xref_off}\n%%EOF\n",
        new_num + 1,
        root.obj_number,
        root.gen_number
    );
    out.extend(x.as_bytes());
    Ok(Cow::Owned(out))
}

fn write_name(out: &mut String, name: &[u8]) {
    out.push('/');
    for &b in name {
        if b.is_ascii_graphic() && !b"()<>[]{}/%#".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "#{b:02X}");
        }
    }
}

fn write_value(out: &mut String, v: &MaybeRef<Object<'_>>) -> Result<(), ImportError> {
    match v {
        MaybeRef::Ref(r) => {
            let _ = write!(out, "{} {} R", r.obj_number, r.gen_number);
            Ok(())
        }
        MaybeRef::NotRef(o) => write_object(out, o),
    }
}

fn write_object(out: &mut String, o: &Object<'_>) -> Result<(), ImportError> {
    match o {
        Object::Null(_) => out.push_str("null"),
        Object::Boolean(b) => out.push_str(if *b { "true" } else { "false" }),
        Object::Number(n) => {
            let _ = write!(out, "{n}");
        }
        Object::Name(n) => write_name(out, n),
        Object::String(s) => {
            out.push('<');
            for b in s.as_bytes() {
                let _ = write!(out, "{b:02X}");
            }
            out.push('>');
        }
        Object::Array(a) => {
            out.push('[');
            for (i, item) in a.raw_iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                write_value(out, &item)?;
            }
            out.push(']');
        }
        Object::Dict(d) => {
            out.push_str("<<");
            for (k, v) in d.entries() {
                out.push(' ');
                write_name(out, &k);
                out.push(' ');
                write_value(out, &v)?;
            }
            out.push_str(" >>");
        }
        Object::Stream(_) => return Err(ImportError::Malformed("unexpected stream in the PDF catalog".into())),
    }
    Ok(())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn last_startxref(bytes: &[u8]) -> Option<u64> {
    let tail = &bytes[bytes.len().saturating_sub(2048)..];
    let pos = tail.windows(9).rposition(|w| w == b"startxref")?;
    let s: String = tail[pos + 9..].iter().map(|&b| b as char).skip_while(|c| c.is_whitespace()).take_while(|c| c.is_ascii_digit()).collect();
    s.parse().ok()
}

/// Highest "N G obj" object number written in the file (objects inside object
/// streams are covered by the cross-reference count instead).
fn max_object_number(bytes: &[u8]) -> u32 {
    let mut max = 0u32;
    let mut i = 0;
    while let Some(p) = bytes[i..].windows(4).position(|w| w == b" obj") {
        let end = i + p;
        // Walk back over "G" and "N".
        let mut j = end;
        let mut nums = Vec::new();
        for _ in 0..2 {
            while j > 0 && bytes[j - 1] == b' ' {
                j -= 1;
            }
            let stop = j;
            while j > 0 && bytes[j - 1].is_ascii_digit() {
                j -= 1;
            }
            if j == stop {
                break;
            }
            nums.push(std::str::from_utf8(&bytes[j..stop]).ok().and_then(|s| s.parse::<u32>().ok()));
        }
        if let [Some(_gen), Some(num)] = nums[..] {
            max = max.max(num);
        }
        i = end + 4;
    }
    max
}

/// A small PDF with layers, for tests: "WALLS" (on), "FURNITURE" (on) and
/// "NOTES" (off by default), each drawing its own lines. With
/// `indirect_properties`, the catalog refers to /OCProperties by reference.
#[doc(hidden)]
pub fn layered_test_pdf(indirect_properties: bool, furniture_shift: f32) -> Vec<u8> {
    layered_test_pdf_with(indirect_properties, furniture_shift, false)
}

/// As [`layered_test_pdf`]; with `xref_stream`, the file ends in a
/// cross-reference stream (PDF 1.5), as many CAD exports do.
#[doc(hidden)]
pub fn layered_test_pdf_with(indirect_properties: bool, furniture_shift: f32, xref_stream: bool) -> Vec<u8> {
    let content = format!(
        "1 w 0 G\n/OC /oc1 BDC 50 50 m 550 50 l 550 350 l 50 350 l h S EMC\n/OC /oc2 BDC {x0} 150 m {x1} 250 l S {x0} 250 m {x1} 150 l S EMC\n/OC /oc3 BDC 300 100 m 500 300 l S EMC\n",
        x0 = 100.0 + furniture_shift,
        x1 = 200.0 + furniture_shift
    );
    let props = "<< /OCGs [5 0 R 6 0 R 7 0 R] /D << /Order [5 0 R 6 0 R 7 0 R] /OFF [7 0 R] >> >>";
    let catalog = if indirect_properties {
        "<< /Type /Catalog /Pages 2 0 R /OCProperties 8 0 R >>".to_string()
    } else {
        format!("<< /Type /Catalog /Pages 2 0 R /OCProperties {props} >>")
    };
    let mut objs = vec![
        catalog,
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Contents 4 0 R /Resources << /Properties << /oc1 5 0 R /oc2 6 0 R /oc3 7 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}endstream", content.len(), content),
        "<< /Type /OCG /Name (WALLS) >>".to_string(),
        "<< /Type /OCG /Name <FEFF004600550052004E0049005400550052004500> >>".to_string(),
        "<< /Type /OCG /Name (NOTES) >>".to_string(),
    ];
    if indirect_properties {
        objs.push(props.to_string());
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
    }
    let xref = out.len();
    if xref_stream {
        let n = objs.len() + 1; // the stream's own object number
        let mut data = vec![0u8, 0, 0, 0, 0, 0xFF, 0xFF];
        for off in offsets.iter().copied().chain([xref]) {
            data.push(1);
            data.extend((off as u32).to_be_bytes());
            data.extend([0, 0]);
        }
        out.extend(format!("{n} 0 obj\n<< /Type /XRef /Size {} /W [1 4 2] /Root 1 0 R /Length {} >>\nstream\n", n + 1, data.len()).as_bytes());
        out.extend(&data);
        out.extend(format!("\nendstream\nendobj\nstartxref\n{xref}\n%%EOF\n").as_bytes());
        return out;
    }
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, xref).as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{extract_page_content, import_page_bytes, ImportLimits};

    fn ink(bytes: &[u8]) -> usize {
        let p = import_page_bytes(bytes, "l.pdf", 0, 72.0, &ImportLimits::default()).unwrap();
        p.raster.data.iter().filter(|&&v| v < 128).count()
    }

    #[test]
    fn layers_are_listed_with_names_and_defaults() {
        for indirect in [false, true] {
            let l = list_layers(&layered_test_pdf(indirect, 0.0)).unwrap();
            let want = [("WALLS", true), ("FURNITURE", true), ("NOTES", false)];
            assert_eq!(l.iter().map(|x| (x.name.as_str(), x.visible_by_default)).collect::<Vec<_>>(), want);
        }
        let plain = plandiff_test_plain_pdf();
        assert!(list_layers(&plain).unwrap().is_empty());
    }

    fn plandiff_test_plain_pdf() -> Vec<u8> {
        let mut b = layered_test_pdf(false, 0.0);
        // Same file without layer declarations: drop the /OCProperties entry.
        let s = String::from_utf8_lossy(&b).replace("/OCProperties << /OCGs [5 0 R 6 0 R 7 0 R] /D << /Order [5 0 R 6 0 R 7 0 R] /OFF [7 0 R] >> >>", "                                                                                         ");
        b = s.into_bytes();
        b
    }

    #[test]
    fn hiding_and_showing_layers_changes_rendering_and_geometry() {
        for indirect in [false, true] {
            let pdf = layered_test_pdf(indirect, 0.0);
            let base = ink(&pdf);
            let hide = |name: &str| apply_layer_choices(&pdf, &[LayerChoice { name: name.into(), visible: false }]).unwrap().into_owned();
            let no_furniture = hide("FURNITURE");
            assert!(no_furniture.starts_with(&pdf), "incremental update keeps the original bytes");
            assert!(ink(&no_furniture) < base, "furniture hidden");
            assert!(ink(&hide("WALLS")) < ink(&no_furniture), "walls are the larger layer");
            // NOTES is off by default; turning it on adds ink.
            let notes = apply_layer_choices(&pdf, &[LayerChoice { name: "NOTES".into(), visible: true }]).unwrap().into_owned();
            assert!(ink(&notes) > base);
            // Vector extraction follows the same choices.
            let seg = |b: &[u8]| extract_page_content(b, 0, 72.0, &ImportLimits::default()).unwrap().segments.len();
            assert!(seg(&no_furniture) < seg(&pdf));
            // The layer list of the modified file reflects the new state.
            let l = list_layers(&no_furniture).unwrap();
            assert_eq!(l.iter().find(|x| x.name == "FURNITURE").unwrap().visible_by_default, false);
        }
    }

    #[test]
    fn files_with_cross_reference_streams_take_the_update() {
        let pdf = layered_test_pdf_with(true, 0.0, true);
        assert_eq!(list_layers(&pdf).unwrap().len(), 3);
        let hidden = apply_layer_choices(&pdf, &[LayerChoice { name: "FURNITURE".into(), visible: false }]).unwrap().into_owned();
        assert!(ink(&hidden) < ink(&pdf));
        assert_eq!(list_layers(&hidden).unwrap().iter().find(|x| x.name == "FURNITURE").unwrap().visible_by_default, false);
    }

    #[test]
    fn choices_that_change_nothing_return_the_same_bytes() {
        let pdf = layered_test_pdf(false, 0.0);
        let same = |c: &[LayerChoice]| matches!(apply_layer_choices(&pdf, c).unwrap(), Cow::Borrowed(_));
        assert!(same(&[]));
        assert!(same(&[LayerChoice { name: "WALLS".into(), visible: true }]));
        assert!(same(&[LayerChoice { name: "NOTES".into(), visible: false }]));
        assert!(same(&[LayerChoice { name: "NO SUCH LAYER".into(), visible: false }]));
    }

    #[test]
    fn helpers() {
        assert_eq!(text_string(b"\xFE\xFF\x06\x45\x06\x44"), "\u{645}\u{644}");
        assert_eq!(text_string(b"A-FURN"), "A-FURN");
        assert_eq!(max_object_number(b"1 0 obj\n<<>>\nendobj\n12 0 obj\n<<>>\nendobj\n"), 12);
        assert_eq!(last_startxref(b"...startxref\n1234\n%%EOF\n"), Some(1234));
        let mut s = String::new();
        write_name(&mut s, b"A B/C");
        assert_eq!(s, "/A#20B#2FC");
    }
}

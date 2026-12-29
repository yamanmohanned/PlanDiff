use clap::{Parser, Subcommand};
use plandiff_contracts::{ComparisonSettings, Point};
use plandiff_core::{compare_files, png_gray, png_rgba, report, CancelToken};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "plandiff", version, about = "PlanDiff by VELQOR - architectural revision comparison")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Describe a document (format, pages, content kind) without rendering it.
    Inspect { file: PathBuf },
    /// Compare two revisions of a sheet and write the result, CSV and evidence images.
    Compare {
        original: PathBuf,
        revised: PathBuf,
        #[arg(long, default_value_t = 0)]
        original_page: u32,
        #[arg(long, default_value_t = 0)]
        revised_page: u32,
        #[arg(long, default_value_t = 150.0)]
        dpi: f64,
        #[arg(long)]
        tolerance: Option<f64>,
        /// Manual alignment: "x,y=>x,y;..." pairs of original=>revised pixels.
        #[arg(long)]
        control_points: Option<String>,
        #[arg(long, default_value = "plandiff-out")]
        out: PathBuf,
    },
    /// Write a synthetic revision pair with ground truth.
    Synth {
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long, default_value_t = 5)]
        changes: usize,
        /// Sheet size in pixels at 150 DPI (default A4 landscape: 1754 x 1240; A1: 4967 x 3508).
        #[arg(long, default_value_t = 1754.0)]
        width: f32,
        #[arg(long, default_value_t = 1240.0)]
        height: f32,
        #[arg(long, default_value = "synthetic")]
        out: PathBuf,
    },
    /// Match the sheets of two drawing sets (multi-page PDFs or images).
    MatchSets {
        original: PathBuf,
        revised: PathBuf,
        /// Print the full result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Write a synthetic pair of drawing sets (reordered, one sheet removed, one added) with ground truth.
    SynthSet {
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long, default_value_t = 6)]
        sheets: usize,
        /// Write text as outlines (no native PDF text), like many scanned or exported sets.
        #[arg(long)]
        outlined_text: bool,
        #[arg(long, default_value = "synthetic-set")]
        out: PathBuf,
    },
    /// Run the benchmark suite and print a Markdown table.
    Eval {
        #[arg(long, default_value = "dev")]
        split: String,
        #[arg(long, default_value_t = 10)]
        pairs: usize,
        #[arg(long, default_value_t = 4)]
        threads: usize,
        #[arg(long)]
        json: Option<PathBuf>,
        /// Override the significance distance (px) for tuning on the dev split.
        #[arg(long)]
        significance: Option<f64>,
        /// Only run scenarios whose name contains this text.
        #[arg(long)]
        only: Option<String>,
    },
}

fn parse_points(s: &str) -> Result<Vec<(Point, Point)>, String> {
    s.split(';')
        .filter(|p| !p.trim().is_empty())
        .map(|pair| {
            let (a, b) = pair.split_once("=>").ok_or("expected x,y=>x,y")?;
            let pt = |t: &str| -> Result<Point, String> {
                let (x, y) = t.trim().split_once(',').ok_or("expected x,y")?;
                Ok(Point::new(x.trim().parse().map_err(|_| "bad number")?, y.trim().parse().map_err(|_| "bad number")?))
            };
            Ok((pt(a)?, pt(b)?))
        })
        .collect()
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    match Cli::parse().cmd {
        Cmd::Inspect { file } => {
            let info = plandiff_import::inspect_file(&file, &Default::default())?;
            println!("{}", serde_json::to_string_pretty(&info)?);
        }
        Cmd::Compare { original, revised, original_page, revised_page, dpi, tolerance, control_points, out } => {
            let mut settings = ComparisonSettings { render_dpi: dpi, ..Default::default() };
            if let Some(t) = tolerance {
                settings.tolerance_px = t;
            }
            if let Some(cp) = control_points {
                let pts = parse_points(&cp)?;
                settings.manual_transform = Some(
                    plandiff_core::registration::transform_from_control_points(&pts).ok_or("need at least one control point pair")?,
                );
            }
            let c = compare_files(&original, original_page, &revised, revised_page, &settings, &CancelToken::new(), &|s| eprintln!("  stage: {s:?}"))?;
            std::fs::create_dir_all(&out)?;
            std::fs::write(out.join("result.json"), report::to_json(&c.result))?;
            let csv = report::to_csv(&c.result);
            report::validate_csv(&c.result, &csv)?;
            std::fs::write(out.join("changes.csv"), csv)?;
            std::fs::write(out.join("overlay.png"), png_rgba(&plandiff_raster_diff::render_overlay(&c.layers, &c.revised)))?;
            std::fs::write(out.join("heatmap.png"), png_rgba(&plandiff_raster_diff::render_heatmap(&c.layers, settings.tolerance_px)))?;
            std::fs::write(out.join("aligned-original.png"), png_gray(&c.layers.aligned_original))?;
            let r = &c.result;
            println!(
                "registration: {:?} {:?} scale={:.4} rot={:.3}deg inliers={:.1}% residual median={:.2}px coverage={:.1}%",
                r.registration.quality,
                r.registration.kind,
                r.registration.scale,
                r.registration.rotation_deg,
                r.registration.inlier_ratio * 100.0,
                r.registration.median_residual_px,
                r.registration.overlap_coverage * 100.0
            );
            println!("changes: {} (authoritative: {})", r.changes.len(), r.authoritative);
            for ch in &r.changes {
                println!(
                    "  {} {:<22} conf={:.2} at ({:.0},{:.0})-({:.0},{:.0})",
                    ch.id, ch.category.label(), ch.confidence, ch.bounds_revised.x0, ch.bounds_revised.y0, ch.bounds_revised.x1, ch.bounds_revised.y1
                );
            }
            for w in &r.warnings {
                println!("warning: {w}");
            }
            println!("timings: {:?}", r.timings);
            println!("written to {}", out.display());
        }
        Cmd::MatchSets { original, revised, json } => {
            let limits = plandiff_import::ImportLimits::default();
            let fp = |p: &PathBuf| -> Result<_, Box<dyn std::error::Error>> {
                let bytes = plandiff_import::read_source(p, &limits)?;
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Ok(plandiff_sheets::fingerprint_document(&bytes, &name, &limits, &|| false, &|_, _| {})?)
            };
            let t = std::time::Instant::now();
            let m = plandiff_sheets::match_sets(&fp(&original)?, &fp(&revised)?);
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                let id = |set: &[plandiff_sheets::SheetSummary], p: u32| set.iter().find(|s| s.page_index == p).and_then(|s| s.sheet_id.clone()).unwrap_or_else(|| "-".into());
                println!("original page | sheet | revised page | sheet | score | review | evidence");
                for p in &m.pairs {
                    println!(
                        "{} | {} | {} | {} | {:.2} | {} | {}",
                        p.original_page + 1, id(&m.original, p.original_page), p.revised_page + 1, id(&m.revised, p.revised_page), p.score,
                        if p.needs_review { "check" } else { "" }, p.reasons.join("; ")
                    );
                }
                for p in &m.unmatched_original {
                    println!("{} | {} | - | - | | | no match in the revised set", p + 1, id(&m.original, *p));
                }
                for p in &m.unmatched_revised {
                    println!("- | - | {} | {} | | | new in the revised set", p + 1, id(&m.revised, *p));
                }
                for n in &m.notes {
                    println!("note: {n}");
                }
                eprintln!("matched in {:.2} s", t.elapsed().as_secs_f64());
            }
        }
        Cmd::SynthSet { seed, sheets, outlined_text, out } => {
            let sheets = sheets.clamp(2, 200);
            let p = plandiff_synth::generate_set_pair(seed, sheets, sheets / 2, !outlined_text);
            std::fs::create_dir_all(&out)?;
            std::fs::write(out.join("original-set.pdf"), &p.original_pdf)?;
            std::fs::write(out.join("revised-set.pdf"), &p.revised_pdf)?;
            let truth = serde_json::json!({
                "pairs (original page, revised page), 0-based": p.pairs,
                "removed original page": p.dropped_original,
                "added revised page": p.added_revised,
            });
            std::fs::write(out.join("truth.json"), serde_json::to_string_pretty(&truth)?)?;
            println!("wrote a {sheets}-sheet set pair to {}", out.display());
        }
        Cmd::Synth { seed, changes, width, height, out } => {
            let mut spec = plandiff_synth::PairSpec::clean(seed, changes);
            spec.width = width;
            spec.height = height;
            let pair = plandiff_synth::generate_pair(&spec);
            std::fs::create_dir_all(&out)?;
            std::fs::write(out.join("original.png"), png_gray(&pair.original))?;
            std::fs::write(out.join("revised.png"), png_gray(&pair.revised))?;
            std::fs::write(out.join("original.pdf"), plandiff_synth::render::to_pdf(&pair.original_scene, plandiff_synth::UNITS_DPI))?;
            std::fs::write(out.join("revised.pdf"), plandiff_synth::render::to_pdf(&pair.revised_scene, plandiff_synth::UNITS_DPI))?;
            std::fs::write(out.join("truth.json"), serde_json::to_string_pretty(&pair.truth)?)?;
            println!("wrote {} ground-truth changes to {}", pair.truth.len(), out.display());
        }
        Cmd::Eval { split, pairs, threads, json, significance, only } => {
            let split = match split.as_str() {
                "dev" => plandiff_eval::Split::Dev,
                "holdout" => plandiff_eval::Split::Holdout,
                other => return Err(format!("unknown split {other}").into()),
            };
            let mut settings = ComparisonSettings::default();
            if let Some(v) = significance {
                settings.significance_px = v;
            }
            let outcomes = plandiff_eval::run_suite_filtered(split, pairs, threads, &settings, only.as_deref());
            let summary = plandiff_eval::summarize(&outcomes);
            println!("{}", plandiff_eval::markdown(&summary));
            if let Some(p) = json {
                std::fs::write(p, serde_json::to_string_pretty(&(summary, outcomes))?)?;
            }
        }
    }
    Ok(())
}

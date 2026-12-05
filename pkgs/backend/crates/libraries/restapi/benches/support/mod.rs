//! Shared CV-aware reliability helpers for the bench binaries.
//!
//! A benchmark that reports 10x difference at nanosecond scale is not useful if the
//! CV is high. These helpers classify CV into bands, suggest improvements, and
//! append a reliability table to each published section.

use std::time::Duration;

/// Classify a coefficient of variation into a human-readable reliability band.
pub fn cv_status(cv: f64) -> &'static str {
    match cv {
        cv if cv < 0.05 => "excellent",
        cv if cv < 0.10 => "good",
        cv if cv < 0.15 => "moderate",
        cv if cv < 0.25 => "poor",
        _ => "unreliable",
    }
}

/// Return improvement suggestions for a given CV band.
pub fn cv_advice(cv: f64) -> &'static [&'static str] {
    match cv {
        cv if cv < 0.05 => &[],
        cv if cv < 0.10 => &["add 1-2 warmup iterations"],
        cv if cv < 0.15 => &["add 2-3 warmup iterations", "increase sample count"],
        cv if cv < 0.25 => &[
            "add 3-5 warmup iterations",
            "increase sample count to 50+",
            "check for external interference",
        ],
        _ => &[
            "add 5+ warmup iterations",
            "increase sample count to 100+",
            "check for CPU throttling or system load",
        ],
    }
}

/// One row of the reliability table.
pub struct Reliable {
    pub label: String,
    pub mean: Duration,
    pub cv: f64,
}

impl Reliable {
    pub fn new(label: impl Into<String>, mean: Duration, cv: f64) -> Self {
        Self {
            label: label.into(),
            mean,
            cv,
        }
    }
}

/// Build a markdown table for the reliability block.
pub fn cv_table(rows: &[Reliable]) -> String {
    if rows.is_empty() {
        return String::new();
    }

    let mut out = String::from("\n### Reliability\n\n");
    out.push_str("| variant | mean | CV | status |\n");
    out.push_str("|---------|------|----|--------|\n");

    for row in rows {
        out.push_str(&format!(
            "| {} | {:.2?} | {:.1}% | {} |\n",
            row.label,
            row.mean,
            row.cv * 100.0,
            cv_status(row.cv)
        ));
    }

    // Add advice for any noisy rows.
    let noisy: Vec<_> = rows.iter().filter(|r| r.cv >= 0.10).collect();
    if !noisy.is_empty() {
        out.push_str("\n**Suggestions for noisy measurements:**\n");
        for row in noisy {
            out.push_str(&format!("- `{}`: ", row.label));
            for (i, advice) in cv_advice(row.cv).iter().enumerate() {
                if i > 0 {
                    out.push_str("; ");
                }
                out.push_str(advice);
            }
            out.push('\n');
        }
    }

    out
}

/// Fail the test when a result's CV exceeds the threshold.
///
/// When `BENCH_STRICT=1` is set, panics on CV > threshold. Otherwise prints a warning.
pub fn assert_reliable(rows: &[Reliable], threshold: f64) {
    for row in rows {
        if row.cv > threshold {
            let msg = format!(
                "CV {:.1}% exceeds threshold {:.1}% for `{}`",
                row.cv * 100.0,
                threshold * 100.0,
                row.label
            );
            if std::env::var("BENCH_STRICT").is_ok() {
                panic!("{msg}");
            } else {
                eprintln!("⚠️  {msg}");
            }
        }
    }
}
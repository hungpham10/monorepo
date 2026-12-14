//! BM25 scorer (`docs/09 §8.3` step 3): `k1 = 1.2`, `b = 0.75`.
//! `tf` is the field-boost-weighted term frequency (name ×3, brand ×2,
//! health ×2, description ×1 — applied at index build).

pub const K1: f64 = 1.2;
pub const B: f64 = 0.75;

/// Inverse document frequency with +1 smoothing (never negative).
pub fn idf(n_docs: usize, df: usize) -> f64 {
    let n = n_docs as f64;
    let d = df as f64;
    (1.0 + (n - d + 0.5) / (d + 0.5)).ln()
}

/// One posting's contribution: `idf * tf*(k1+1) / (tf + k1*(1-b+b*dl/avgdl))`.
pub fn score(tf: f64, doc_len: u32, avg_dl: f32, idf: f64) -> f64 {
    if tf <= 0.0 || avg_dl <= 0.0 {
        return 0.0;
    }
    let dl = doc_len as f64;
    let avg = avg_dl as f64;
    let denom = tf + K1 * (1.0 - B + B * dl / avg);
    idf * (tf * (K1 + 1.0) / denom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_computed() {
        // N=3, df=2 → idf = ln(1 + (3-2+0.5)/(2+0.5)) = ln(1.6)
        let idf = idf(3, 2);
        assert!((idf - 1.6f64.ln()).abs() < 1e-12, "idf={idf}");
        // tf=2, dl=10, avgdl=20 → denom = 2 + 1.2*(0.25 + 0.75*0.5) = 2 + 1.2*0.625 = 2.75
        let expected = idf * (2.0 * 2.2 / 2.75);
        let got = score(2.0, 10, 20.0, idf);
        assert!(
            (got - expected).abs() < 1e-12,
            "got={got} expected={expected}"
        );
        assert_eq!(score(0.0, 10, 20.0, idf), 0.0);
        assert_eq!(score(1.0, 10, 0.0, idf), 0.0);
    }
}

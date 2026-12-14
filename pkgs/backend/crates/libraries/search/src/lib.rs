//! Pure search algorithms (`docs/09`): inverted index + BM25 ranking,
//! prefix expansion, structured facet filtering and price-range filtering.
//!
//! No DB, no async, no tenant knowledge: [`Index::build`] takes plain
//! [`Document`]s, [`Index::search`] returns ranked [`SearchHit`]s. The same
//! index backs REST `/v1/search`; `data` maps catalog products to documents
//! and owns persistence.

pub mod bm25;
pub mod normalize;

pub use normalize::{normalize_text, tokenize};

use std::collections::{HashMap, HashSet};

/// Bump when normalization/tokenization or the BM25 formula changes
/// (`docs/09 §5`, §14): persisted indexes with an older format must be
/// rebuilt, never reused with new queries.
pub const INDEX_FORMAT: i16 = 1;

/// Field bitmask bits in postings.
const F_NAME: u8 = 1;
const F_BRAND: u8 = 2;
const F_HEALTH: u8 = 4;
const F_DESC: u8 = 8;

const BOOST_NAME: f64 = 3.0;
const BOOST_BRAND: f64 = 2.0;
const BOOST_HEALTH: f64 = 2.0;
const BOOST_DESC: f64 = 1.0;

/// One indexable document (no presentation fields beyond ranking/facets).
#[derive(Debug, Clone)]
pub struct Document {
    pub key: String,
    pub name: String,
    pub brand: String,
    pub health_needs: Vec<String>,
    pub description: String,
    pub product_type: String,
    pub life_stage: String,
    pub species: Option<String>,
    pub price_value: Option<f64>,
}

/// Search parameters (already validated by the caller).
#[derive(Debug, Clone, Default)]
pub struct SearchRequest {
    pub query: String,
    pub types: Vec<String>,
    pub life_stages: Vec<String>,
    pub health_needs: Vec<String>,
    pub species: Vec<String>,
    pub brands: Vec<String>,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub key: String,
    pub score: f64,
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    /// Candidate count after filters, before pagination.
    pub total: usize,
}

/// `(term, df, [(doc_idx, field_mask, weighted_tf)])` — one vocabulary row.
pub type TermPostings = (String, u32, Vec<(u32, u8, f32)>);

#[derive(Debug, Clone)]
struct Posting {
    doc: u32,
    fields: u8,
    /// Field-boost-weighted term frequency.
    tf_w: f32,
}

/// Immutable per-version index (`docs/09 §6`). `doc_idx` follows the input
/// order (callers pass products sorted by id → deterministic).
#[derive(Debug, Clone)]
pub struct Index {
    terms: Vec<String>,
    term_id: HashMap<String, u32>,
    /// `[term_id] → postings`.
    postings: Vec<Vec<Posting>>,
    df: Vec<u32>,
    doc_len: Vec<u32>,
    avg_dl: f32,
    by_type: HashMap<String, Vec<u64>>,
    by_stage: HashMap<String, Vec<u64>>,
    by_need: HashMap<String, Vec<u64>>,
    by_species: HashMap<String, Vec<u64>>,
    by_brand: HashMap<String, Vec<u64>>,
    /// `(price, doc_idx)` sorted ascending.
    price_sorted: Vec<(f64, u32)>,
    docs: Vec<Document>,
}

fn set_bitset(map: &mut HashMap<String, Vec<u64>>, words: usize, key: &str, doc: u32) {
    let bits = map.entry(key.to_string()).or_insert_with(|| vec![0; words]);
    bits[(doc / 64) as usize] |= 1u64 << (doc % 64);
}

fn bitset_matches(bits: &[u64], doc: u32) -> bool {
    bits.get((doc / 64) as usize)
        .is_some_and(|w| w & (1u64 << (doc % 64)) != 0)
}

impl Index {
    /// Build an index over `docs` (order preserved as `doc_idx`).
    pub fn build(docs: Vec<Document>) -> Self {
        let n = docs.len();
        let words = n.div_ceil(64).max(1);
        let mut vocab: HashMap<String, Vec<Posting>> = HashMap::new();
        let mut doc_len: Vec<u32> = Vec::with_capacity(n);
        let mut by_type = HashMap::new();
        let mut by_stage = HashMap::new();
        let mut by_need = HashMap::new();
        let mut by_species = HashMap::new();
        let mut by_brand = HashMap::new();
        let mut price_sorted: Vec<(f64, u32)> = Vec::new();

        for (idx, doc) in docs.iter().enumerate() {
            let doc_idx = idx as u32;
            struct FieldInput {
                bit: u8,
                boost: f64,
                tokens: Vec<String>,
            }
            let health_tokens: Vec<String> =
                doc.health_needs.iter().flat_map(|h| tokenize(h)).collect();
            let fields = [
                FieldInput {
                    bit: F_NAME,
                    boost: BOOST_NAME,
                    tokens: tokenize(&doc.name),
                },
                FieldInput {
                    bit: F_BRAND,
                    boost: BOOST_BRAND,
                    tokens: tokenize(&doc.brand),
                },
                FieldInput {
                    bit: F_HEALTH,
                    boost: BOOST_HEALTH,
                    tokens: health_tokens,
                },
                FieldInput {
                    bit: F_DESC,
                    boost: BOOST_DESC,
                    tokens: tokenize(&doc.description),
                },
            ];
            let mut len: u32 = 0;
            // term → (field mask, weighted tf) within this doc
            let mut per_term: HashMap<String, (u8, f32)> = HashMap::new();
            for field in &fields {
                len += field.tokens.len() as u32;
                let mut counts: HashMap<&str, u32> = HashMap::new();
                for t in &field.tokens {
                    *counts.entry(t.as_str()).or_default() += 1;
                }
                for (term, c) in counts {
                    let e = per_term.entry(term.to_string()).or_insert((0, 0.0));
                    e.0 |= field.bit;
                    e.1 += (field.boost * c as f64) as f32;
                }
            }
            doc_len.push(len);
            for (term, (mask, tf_w)) in per_term {
                vocab.entry(term).or_default().push(Posting {
                    doc: doc_idx,
                    fields: mask,
                    tf_w,
                });
            }

            set_bitset(&mut by_type, words, &doc.product_type, doc_idx);
            set_bitset(&mut by_stage, words, &doc.life_stage, doc_idx);
            for need in &doc.health_needs {
                set_bitset(&mut by_need, words, need, doc_idx);
            }
            if let Some(s) = &doc.species {
                set_bitset(&mut by_species, words, s, doc_idx);
            }
            set_bitset(&mut by_brand, words, &normalize_text(&doc.brand), doc_idx);
            if let Some(price) = doc.price_value {
                price_sorted.push((price, doc_idx));
            }
        }
        price_sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut terms: Vec<String> = vocab.keys().cloned().collect();
        terms.sort();
        let mut postings: Vec<Vec<Posting>> = Vec::with_capacity(terms.len());
        let mut df: Vec<u32> = Vec::with_capacity(terms.len());
        let mut term_id: HashMap<String, u32> = HashMap::with_capacity(terms.len());
        for (id, term) in terms.iter().enumerate() {
            let mut ps = vocab.remove(term).unwrap_or_default();
            ps.sort_by_key(|p| p.doc);
            df.push(ps.len() as u32);
            postings.push(ps);
            term_id.insert(term.clone(), id as u32);
        }
        let avg_dl = if n == 0 {
            0.0
        } else {
            doc_len.iter().sum::<u32>() as f32 / n as f32
        };

        Self {
            terms,
            term_id,
            postings,
            df,
            doc_len,
            avg_dl,
            by_type,
            by_stage,
            by_need,
            by_species,
            by_brand,
            price_sorted,
            docs,
        }
    }

    /// Empty index (no documents).
    pub fn empty() -> Self {
        Self::build(Vec::new())
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn avg_dl(&self) -> f32 {
        self.avg_dl
    }

    /// Vocabulary with df + postings, for durable storage (`sys_search_term`).
    pub fn terms_postings(&self) -> Vec<TermPostings> {
        self.terms
            .iter()
            .enumerate()
            .map(|(id, term)| {
                (
                    term.clone(),
                    self.df[id],
                    self.postings[id]
                        .iter()
                        .map(|p| (p.doc, p.fields, p.tf_w))
                        .collect(),
                )
            })
            .collect()
    }

    /// Term ids whose term starts with `prefix` (exact term included):
    /// range over the sorted vocabulary.
    fn prefix_range(&self, prefix: &str) -> (usize, usize) {
        let lo = self.terms.partition_point(|t| t.as_str() < prefix);
        let hi = self
            .terms
            .partition_point(|t| t.as_str() < prefix || t.starts_with(prefix));
        (lo, hi)
    }

    fn facet_ok(map: &HashMap<String, Vec<u64>>, values: &[String], doc: u32) -> bool {
        if values.is_empty() {
            return true;
        }
        values
            .iter()
            .any(|v| map.get(v).is_some_and(|bits| bitset_matches(bits, doc)))
    }

    /// Run the query pipeline (`docs/09 §8.3`): normalize → recall
    /// (exact ∪ prefix per token, AND across tokens) → facets → price range →
    /// BM25 score → order (score desc, key asc) → paginate.
    pub fn search(&self, req: &SearchRequest) -> SearchResult {
        let tokens = tokenize(&req.query);
        if tokens.is_empty() || self.docs.is_empty() {
            return SearchResult {
                hits: Vec::new(),
                total: 0,
            };
        }
        let n_docs = self.docs.len();

        // Recall: token → matching term ids.
        let mut per_token_terms: Vec<Vec<u32>> = Vec::with_capacity(tokens.len());
        for tok in &tokens {
            let (lo, hi) = if tok.chars().count() >= 2 {
                self.prefix_range(tok)
            } else {
                // single-char numbers: exact only
                match self.term_id.get(tok) {
                    Some(&id) => (id as usize, id as usize + 1),
                    None => (0, 0),
                }
            };
            per_token_terms.push((lo..hi).map(|i| i as u32).collect());
        }
        if per_token_terms.iter().any(|v| v.is_empty()) {
            return SearchResult {
                hits: Vec::new(),
                total: 0,
            };
        }

        // Candidate docs: AND across tokens (union of postings per token).
        let mut candidates: HashSet<u32> = HashSet::new();
        for (i, term_ids) in per_token_terms.iter().enumerate() {
            let mut docs_i: HashSet<u32> = HashSet::new();
            for &tid in term_ids {
                for p in &self.postings[tid as usize] {
                    docs_i.insert(p.doc);
                }
            }
            if i == 0 {
                candidates = docs_i;
            } else {
                candidates.retain(|d| docs_i.contains(d));
            }
            if candidates.is_empty() {
                return SearchResult {
                    hits: Vec::new(),
                    total: 0,
                };
            }
        }

        // Price slice once (docs in range), reused per candidate.
        let in_price: Option<HashSet<u32>> = if req.price_min.is_some() || req.price_max.is_some() {
            let lo = match req.price_min {
                Some(min) => self.price_sorted.partition_point(|(p, _)| *p < min),
                None => 0,
            };
            let hi = match req.price_max {
                Some(max) => self.price_sorted.partition_point(|(p, _)| *p <= max),
                None => self.price_sorted.len(),
            };
            Some(self.price_sorted[lo..hi].iter().map(|(_, d)| *d).collect())
        } else {
            None
        };

        // Facet + price filter, then score.
        let mut scored: Vec<(f64, String)> = Vec::new();
        for &doc in &candidates {
            if !Self::facet_ok(&self.by_type, &req.types, doc)
                || !Self::facet_ok(&self.by_stage, &req.life_stages, doc)
                || !Self::facet_ok(&self.by_need, &req.health_needs, doc)
                || !Self::facet_ok(&self.by_species, &req.species, doc)
            {
                continue;
            }
            // Brand compares on normalized text (D6).
            if !req.brands.is_empty() {
                let wanted: Vec<String> = req.brands.iter().map(|b| normalize_text(b)).collect();
                if !wanted.iter().any(|w| {
                    self.by_brand
                        .get(w)
                        .is_some_and(|bits| bitset_matches(bits, doc))
                }) {
                    continue;
                }
            }
            if let Some(set) = &in_price
                && !set.contains(&doc)
            {
                continue;
            }

            let dl = self.doc_len[doc as usize];
            let mut total = 0.0f64;
            for term_ids in &per_token_terms {
                for &tid in term_ids {
                    if let Some(p) = self.postings[tid as usize].iter().find(|p| p.doc == doc) {
                        let idf = bm25::idf(n_docs, self.df[tid as usize] as usize);
                        total += bm25::score(p.tf_w as f64, dl, self.avg_dl, idf);
                    }
                }
            }
            scored.push((total, self.docs[doc as usize].key.clone()));
        }

        // Order: score desc, tie-break key asc (stable across builds).
        scored.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
        });
        let total = scored.len();
        let hits: Vec<SearchHit> = scored
            .into_iter()
            .skip(req.offset)
            .take(req.limit.max(1))
            .map(|(score, key)| SearchHit { key, score })
            .collect();
        SearchResult { hits, total }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(key: &str, name: &str, brand: &str, desc: &str) -> Document {
        Document {
            key: key.into(),
            name: name.into(),
            brand: brand.into(),
            health_needs: vec![],
            description: desc.into(),
            product_type: "dry".into(),
            life_stage: "adult".into(),
            species: Some("cat".into()),
            price_value: Some(100_000.0),
        }
    }

    fn req(q: &str) -> SearchRequest {
        SearchRequest {
            query: q.into(),
            limit: 20,
            offset: 0,
            ..Default::default()
        }
    }

    fn keys(r: &SearchResult) -> Vec<&str> {
        r.hits.iter().map(|h| h.key.as_str()).collect()
    }

    #[test]
    fn prefix_and_and_semantics() {
        let idx = Index::build(vec![
            doc("a", "Royal Canin Adult", "royal", "thức ăn cho mèo"),
            doc("b", "Royal Dog", "royal", "thức ăn cho chó"),
            doc("c", "Meo Royal Dinh Duong", "brandx", "hat kho"),
        ]);
        // prefix: roya → royal matches all three (every name contains Royal)
        let prefix_result = idx.search(&req("roya"));
        let mut got = keys(&prefix_result);
        got.sort();
        assert_eq!(got, vec!["a", "b", "c"]);
        // AND across tokens: only a (meo in desc) and c (meo in name) match
        // both; c ranks first ("meo" is a name hit, boost ×3).
        assert_eq!(keys(&idx.search(&req("royal meo"))), vec!["c", "a"]);
        // accent-insensitive: query without accents still finds "Mèo"
        assert!(keys(&idx.search(&req("meo"))).contains(&"a"));
        // empty / no match
        assert_eq!(idx.search(&req("zzzzz")).total, 0);
        assert_eq!(idx.search(&req("")).total, 0);
    }

    #[test]
    fn field_boost_name_above_description() {
        let idx = Index::build(vec![
            doc("name-hit", "Hạt gà thượng hạng", "x", "mô tả ngắn gọn"),
            doc(
                "desc-hit",
                "Hạt dinh dưỡng",
                "x",
                "vị gà thơm ngon bổ dưỡng",
            ),
        ]);
        let r = idx.search(&req("ga"));
        assert_eq!(r.hits[0].key, "name-hit");
        assert!(r.hits[0].score > r.hits[1].score);
    }

    #[test]
    fn filters_range_and_pagination() {
        let mut d1 = doc("a", "Hat ga", "royal", "x");
        d1.price_value = Some(50_000.0);
        let mut d2 = doc("b", "Hat ga", "royal", "x");
        d2.price_value = Some(500_000.0);
        d2.product_type = "wet".into();
        let idx = Index::build(vec![d1, d2]);

        let r = idx.search(&SearchRequest {
            query: "hat".into(),
            price_min: Some(100_000.0),
            ..Default::default()
        });
        assert_eq!(keys(&r), vec!["b"]);

        let r = idx.search(&SearchRequest {
            query: "hat".into(),
            types: vec!["wet".into()],
            ..Default::default()
        });
        assert_eq!(keys(&r), vec!["b"]);

        // pagination: limit 1 offset 1 → second key, total stays 2
        let r = idx.search(&SearchRequest {
            query: "hat".into(),
            limit: 1,
            offset: 1,
            ..Default::default()
        });
        assert_eq!(r.total, 2);
        assert_eq!(r.hits.len(), 1);
    }

    #[test]
    fn tie_break_by_key() {
        let idx = Index::build(vec![
            doc("b-key", "Hat ga", "royal", "mo ta giong nhau"),
            doc("a-key", "Hat ga", "royal", "mo ta giong nhau"),
        ]);
        let r = idx.search(&req("hat"));
        assert_eq!(r.hits[0].key, "a-key");
        assert_eq!(r.hits[1].key, "b-key");
    }
}

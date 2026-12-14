//! Normalization + tokenization shared by build and query (`docs/09 §5`).
//!
//! Order: lowercase → fold Vietnamese accents (`đ` → `d`) → separators
//! (`_`, `-`, `/`) and punctuation become spaces → split → stopwords →
//! length rules. [`normalize_text`] is the stored form (`sys_catalog_doc
//! .search_text`); [`tokenize`] derives tokens from the same pipeline, so
//! build and query can never diverge.

const STOPWORDS: &[&str] = &[
    "va", "cua", "cho", "voi", "la", // và của cho với là (folded)
    "cac", "mot", "the", "and", "for",
];

/// Fold one (already lowercased) char: Vietnamese precomposed vowels and
/// `đ` lose their marks. Everything else passes through unchanged.
fn fold_char(c: char) -> char {
    match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ'
        | 'ẫ' | 'ậ' => 'a',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở'
        | 'ỡ' | 'ợ' => 'o',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'û' => {
            'u'
        }
        'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'đ' => 'd',
        other => other,
    }
}

/// Lowercase (Unicode-aware) + accent folding, mapping separators and
/// punctuation to single spaces. Idempotent.
pub fn normalize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        for lc in c.to_lowercase() {
            let f = fold_char(lc);
            if f.is_alphanumeric() {
                out.push(f);
            } else if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        }
    }
    out.trim().to_string()
}

fn is_number_token(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit())
}

/// Tokens of `input`: same normalization as [`normalize_text`], then
/// stopwords dropped, tokens < 2 chars dropped (numbers kept),
/// tokens truncated to 32 chars.
pub fn tokenize(input: &str) -> Vec<String> {
    normalize_text(input)
        .split_whitespace()
        .filter(|t| !STOPWORDS.contains(t))
        .filter(|t| t.chars().count() >= 2 || is_number_token(t))
        .map(|t| t.chars().take(32).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_vietnamese_and_is_idempotent() {
        assert_eq!(normalize_text("Mèo ĐỒ Ăn"), "meo do an");
        assert_eq!(normalize_text(&normalize_text("Mèo ĐỒ Ăn")), "meo do an");
        assert_eq!(normalize_text("Crème brûlée — 71,4%"), "creme brulee 71 4");
    }

    #[test]
    fn tokenize_rules() {
        // stopwords dropped, numbers kept, '-'/'/' split
        assert_eq!(tokenize("thức ăn cho mèo"), vec!["thuc", "an", "meo"]);
        assert_eq!(
            tokenize("royal-canin/adult 1kg"),
            vec!["royal", "canin", "adult", "1kg"]
        );
        assert_eq!(tokenize("x"), Vec::<String>::new());
        assert_eq!(tokenize("7"), vec!["7"]);
        let long = tokenize(&"a".repeat(40));
        assert_eq!(long[0].chars().count(), 32);
    }
}

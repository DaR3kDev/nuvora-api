//! What a person looks for among their movements.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

pub const KINDS: [&str; 3] = ["expense", "income", "transfer"];

pub struct Search {
    /// See `words_of`.
    pub words: Vec<String>,
    pub kind: Option<&'static str>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

impl Search {
    pub fn asks_nothing(&self) -> bool {
        self.words.is_empty()
            && self.kind.is_none()
            && self.from.is_none()
            && self.to.is_none()
            && self.min.is_none()
            && self.max.is_none()
    }
}

/// Without accents or capitals, so "cafe" finds "Café".
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect::<String>()
        .to_lowercase()
}

/// The app writes "$ 50.000": the sign and its number are one word.
pub fn words_of(text: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![];
    for word in fold(text).split_whitespace() {
        match words.last_mut() {
            Some(last)
                if last.ends_with('$') && word.starts_with(|one: char| one.is_ascii_digit()) =>
            {
                last.push_str(word);
            }
            _ => words.push(word.into()),
        }
    }
    words
}

/// One with digits can also be the amount, written with dots or not.
pub fn amount_of(word: &str) -> Option<i64> {
    let digits = word.replace(['$', '.'], "");
    let is_amount =
        (1..=12).contains(&digits.len()) && digits.bytes().all(|one| one.is_ascii_digit());
    is_amount.then(|| digits.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_can_be_typed_in_many_ways() {
        assert_eq!(words_of(" Café  $ 50.000 "), ["cafe", "$50.000"]);
        assert_eq!(words_of("$ almuerzo"), ["$", "almuerzo"]);
        assert_eq!(amount_of("$50.000"), Some(50_000));
        for word in ["$", "cafe", "50k", "1234567890123"] {
            assert_eq!(amount_of(word), None, "{word}");
        }
    }
}

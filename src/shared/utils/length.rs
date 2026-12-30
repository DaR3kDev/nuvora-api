use validator::ValidateLength;

/// A text with the length that JavaScript gives it, which is the one the forms of the app use:
/// Validator alone counts an emoji as one, and there it is two.
struct Text<'a>(&'a str);

impl ValidateLength<u64> for Text<'_> {
    fn length(&self) -> Option<u64> {
        Some(self.0.encode_utf16().count() as u64)
    }
}

pub fn is_at_least(text: &str, min: u64) -> bool {
    Text(text).validate_length(Some(min), None, None)
}

pub fn is_at_most(text: &str, max: u64) -> bool {
    Text(text).validate_length(None, Some(max), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_the_app() {
        for text in ["ñandú", "a😀bc"] {
            assert!(is_at_least(text, 5) && is_at_most(text, 5), "{text}");
            assert!(!is_at_least(text, 6) && !is_at_most(text, 4), "{text}");
        }
    }
}

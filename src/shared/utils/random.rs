use crate::shared::Failure;

const LETTERS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

pub fn bytes<const N: usize>() -> Result<[u8; N], Failure> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Failure::Broken("There is no randomness".into()))?;
    Ok(bytes)
}

/// The key of a session or the id of a user: 32 letters that nobody can guess.
pub fn id() -> Result<String, Failure> {
    let mut id = String::with_capacity(32);
    while id.len() < 32 {
        // Bytes over the last whole round would make the first letters more likely.
        for byte in bytes::<48>()?
            .into_iter()
            .filter(|byte| *byte < 248)
            .take(32 - id.len())
        {
            id.push(LETTERS[usize::from(byte % 62)].into());
        }
    }
    Ok(id)
}

/// Like `crypto.randomUUID()`.
pub fn uuid() -> Result<String, Failure> {
    let mut bytes = bytes::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let text = super::hex(&bytes);
    Ok([
        &text[..8],
        &text[8..12],
        &text[12..16],
        &text[16..20],
        &text[20..],
    ]
    .join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_has_32_letters_and_is_never_the_same() {
        let ids: Vec<_> = (0..50).map(|_| id().unwrap()).collect();
        for one in &ids {
            assert_eq!(one.len(), 32);
            assert!(one.bytes().all(|byte| byte.is_ascii_alphanumeric()));
        }
        let different: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(different.len(), ids.len());
    }
}

//! There is no email to send a link to. Instead, each user keeps a code that changes a forgotten
//! password once. It is shown when it is created, and only its hash is saved.

use super::AuthError;
use crate::modules::Done;
use crate::shared::utils::digest;
use crate::shared::utils::random;

/// Without I, L, O or U, which are easy to mistake for others when copied by hand.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LENGTH: usize = 16;

/// Eighty random bits, in groups of four: "7KQ2-M9XA-…".
pub fn new_code() -> Done<String> {
    let mut code = String::with_capacity(LENGTH + 3);
    for (place, byte) in random::bytes::<LENGTH>()?.into_iter().enumerate() {
        if place > 0 && place % 4 == 0 {
            code.push('-');
        }
        // 32 letters fit exactly in a byte, so all of them are equally likely.
        code.push(LETTERS[usize::from(byte % 32)].into());
    }
    Ok(code)
}

/// As it is compared: whoever types it can skip the hyphens or confuse an O with a zero.
fn fold_code(code: &str) -> String {
    code.to_uppercase()
        .chars()
        .filter(|letter| !letter.is_whitespace() && *letter != '-')
        .map(|letter| match letter {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        })
        .collect()
}

/// A plain hash is enough: the code is random and far too long to guess.
pub fn hash_of(code: &str) -> String {
    digest(fold_code(code))
}

/// Whether some code could be like that.
pub fn check(code: &str) -> Result<(), AuthError> {
    let folded = fold_code(code);
    if folded.len() != LENGTH || !folded.bytes().all(|letter| LETTERS.contains(&letter)) {
        return Err(AuthError::ImpossibleRecoveryCode);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_can_be_typed_in_many_ways() {
        let code = new_code().unwrap();
        assert_eq!(code.len(), 19);
        assert_ne!(code, new_code().unwrap());
        assert_eq!(
            hash_of(&code),
            hash_of(&code.to_lowercase().replace('-', " "))
        );
        assert_eq!(fold_code("o0i1-lL aB"), "001111AB");
        assert!(check(&code).is_ok());
        assert!(check("7KQ2").is_err());
    }
}

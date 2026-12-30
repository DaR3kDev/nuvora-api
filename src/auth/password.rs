use scrypt::{Params, scrypt};
use unicode_normalization::UnicodeNormalization;

use super::random;
use crate::http::Failure;

/// `ln(16384)`, 16 and 1: the ones of Better Auth. Changing them would leave everybody out.
const COST: (u8, u32, u32) = (14, 16, 1);

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Compares all of it, so the time it takes does not tell how much was right.
pub fn same(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .fold(0, |differences, (a, b)| differences | (a ^ b))
            == 0
}

/// Slow on purpose, for whoever steals the database.
fn derive(password: &str, salt: &str) -> Result<String, Failure> {
    let (cost, blocks, lanes) = COST;
    let params = Params::new(cost, blocks, lanes)
        .map_err(|_| Failure::Broken("Wrong scrypt cost".into()))?;
    let password: String = password.nfkc().collect();
    let mut key = [0; 64];
    // The salt is its text, not the bytes that the text stands for.
    scrypt(password.as_bytes(), salt.as_bytes(), &params, &mut key)
        .map_err(|_| Failure::Broken("scrypt failed".into()))?;
    Ok(hex(&key))
}

pub fn hash(password: &str) -> Result<String, Failure> {
    let salt = hex(&random::bytes::<16>()?);
    Ok(format!("{salt}:{}", derive(password, &salt)?))
}

pub fn is_right(hash: &str, password: &str) -> Result<bool, Failure> {
    let (salt, key) = hash
        .split_once(':')
        .ok_or_else(|| Failure::Broken("A password is damaged".into()))?;
    Ok(same(derive(password, salt)?.as_bytes(), key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_ones_that_better_auth_saved() {
        for (hash, password) in serde_json::from_str::<Vec<(String, String)>>(include_str!(
            "../../tests/passwords.json"
        ))
        .unwrap()
        {
            assert!(is_right(&hash, &password).unwrap(), "{password}");
            assert!(!is_right(&hash, &format!("{password} ")).unwrap());
        }
    }

    #[test]
    fn accepts_its_own() {
        let saved = hash("Una clave larga").unwrap();
        assert!(is_right(&saved, "Una clave larga").unwrap());
        assert_ne!(saved, hash("Una clave larga").unwrap());
        assert!(is_right("damaged", "x").is_err());
    }
}

use std::pin::Pin;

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

/// Where the slow part runs. Cloudflare gives very little time to each request, so there it is
/// somewhere else.
pub trait Deriver {
    fn derive<'a>(&'a self, password: &'a str, salt: &'a str) -> Derived<'a>;
}

pub type Derived<'a> = Pin<Box<dyn Future<Output = Result<String, Failure>> + 'a>>;

/// Right here.
pub struct Here;

impl Deriver for Here {
    fn derive<'a>(&'a self, password: &'a str, salt: &'a str) -> Derived<'a> {
        Box::pin(async move { derive(password, salt) })
    }
}

/// Slow on purpose, for whoever steals the database.
pub fn derive(password: &str, salt: &str) -> Result<String, Failure> {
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

pub async fn hash(deriver: &dyn Deriver, password: &str) -> Result<String, Failure> {
    let salt = hex(&random::bytes::<16>()?);
    Ok(format!("{salt}:{}", deriver.derive(password, &salt).await?))
}

pub async fn is_right(deriver: &dyn Deriver, hash: &str, password: &str) -> Result<bool, Failure> {
    let (salt, key) = hash
        .split_once(':')
        .ok_or_else(|| Failure::Broken("A password is damaged".into()))?;
    let derived = deriver.derive(password, salt).await?;
    Ok(same(derived.as_bytes(), key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use super::*;

    fn check(saved: &str, password: &str) -> Result<bool, Failure> {
        block_on(is_right(&Here, saved, password))
    }

    #[test]
    fn accepts_the_ones_that_better_auth_saved() {
        for (hash, password) in serde_json::from_str::<Vec<(String, String)>>(include_str!(
            "../../tests/passwords.json"
        ))
        .unwrap()
        {
            assert!(check(&hash, &password).unwrap(), "{password}");
            assert!(!check(&hash, &format!("{password} ")).unwrap());
        }
    }

    #[test]
    fn accepts_its_own() {
        let saved = block_on(hash(&Here, "Una clave larga")).unwrap();
        assert!(check(&saved, "Una clave larga").unwrap());
        assert_ne!(saved, block_on(hash(&Here, "Una clave larga")).unwrap());
        assert!(check("damaged", "x").is_err());
    }
}

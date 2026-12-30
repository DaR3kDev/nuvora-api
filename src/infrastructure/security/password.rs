//! How the passwords are kept: nobody can read them back, not even with the database.

use std::pin::Pin;

use argon2::{Algorithm, Argon2, Version};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::shared::Failure;
use crate::shared::utils::{hex, random};

/// Slow on purpose, for whoever steals the database.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Recipe {
    /// The new ones. It takes a lot of memory, which is what makes guessing with graphics cards
    /// expensive.
    Argon2id,
    /// The ones of version 2, made with Better Auth. They still work, and none is made.
    Scrypt,
}

/// How each new one starts, as all the servers write it: 46 MB of memory, twice over.
const ARGON2ID: &str = "$argon2id$v=19$m=47104,t=2,p=1$";
const MEMORY: u32 = 47_104;
const PASSES: u32 = 2;
/// `ln(16384)`, 16 and 1: the ones of Better Auth. Others would leave those people out.
const SCRYPT: (u8, u32, u32) = (14, 16, 1);

/// Compares all of it, so the time it takes does not tell how much was right.
fn same(one: &[u8], other: &[u8]) -> bool {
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
    fn derive<'a>(&'a self, recipe: Recipe, password: &'a str, salt: &'a str) -> Derived<'a>;
}

pub type Derived<'a> = Pin<Box<dyn Future<Output = Result<String, Failure>> + 'a>>;

/// Right here.
pub struct Here;

impl Deriver for Here {
    fn derive<'a>(&'a self, recipe: Recipe, password: &'a str, salt: &'a str) -> Derived<'a> {
        Box::pin(async move { derive(recipe, password, salt) })
    }
}

/// Both the salt and what it gives are as each recipe writes them.
pub fn derive(recipe: Recipe, password: &str, salt: &str) -> Result<String, Failure> {
    let broken = |what: &str| Failure::Broken(format!("{recipe:?} failed: {what}"));
    let password: String = password.nfkc().collect();
    match recipe {
        Recipe::Argon2id => {
            let salt = STANDARD_NO_PAD
                .decode(salt)
                .map_err(|_| broken("the salt"))?;
            let params =
                argon2::Params::new(MEMORY, PASSES, 1, None).map_err(|_| broken("the cost"))?;
            let mut key = [0; 32];
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(password.as_bytes(), &salt, &mut key)
                .map_err(|_| broken("the key"))?;
            Ok(STANDARD_NO_PAD.encode(key))
        }
        Recipe::Scrypt => {
            let (cost, blocks, lanes) = SCRYPT;
            let params =
                scrypt::Params::new(cost, blocks, lanes).map_err(|_| broken("the cost"))?;
            let mut key = [0; 64];
            // The salt is its text, not the bytes that the text stands for.
            scrypt::scrypt(password.as_bytes(), salt.as_bytes(), &params, &mut key)
                .map_err(|_| broken("the key"))?;
            Ok(hex(&key))
        }
    }
}

pub async fn hash(deriver: &dyn Deriver, password: &str) -> Result<String, Failure> {
    let salt = STANDARD_NO_PAD.encode(random::bytes::<16>()?);
    let key = deriver.derive(Recipe::Argon2id, password, &salt).await?;
    Ok(format!("{ARGON2ID}{salt}${key}"))
}

/// The recipe of a saved one, its salt and its key.
fn parts(hash: &str) -> Result<(Recipe, &str, &str), Failure> {
    let parts = match hash.strip_prefix(ARGON2ID) {
        Some(rest) => rest
            .split_once('$')
            .map(|(salt, key)| (Recipe::Argon2id, salt, key)),
        None => hash
            .split_once(':')
            .map(|(salt, key)| (Recipe::Scrypt, salt, key)),
    };
    parts.ok_or_else(|| Failure::Broken("A password is damaged".into()))
}

pub async fn is_right(deriver: &dyn Deriver, hash: &str, password: &str) -> Result<bool, Failure> {
    let (recipe, salt, key) = parts(hash)?;
    let derived = deriver.derive(recipe, password, salt).await?;
    Ok(same(derived.as_bytes(), key.as_bytes()))
}

/// For who is still outside. It does the work of both recipes, whether there is somebody or not, so
/// the time does not tell who has an account.
pub async fn is_right_for(
    deriver: &dyn Deriver,
    hash: Option<&str>,
    password: &str,
) -> Result<bool, Failure> {
    let saved = hash.map(parts).transpose()?;
    let mut is_right = false;
    for recipe in [Recipe::Argon2id, Recipe::Scrypt] {
        match saved {
            Some((used, salt, key)) if used == recipe => {
                let derived = deriver.derive(recipe, password, salt).await?;
                is_right = same(derived.as_bytes(), key.as_bytes());
            }
            _ => {
                let salt = STANDARD_NO_PAD.encode(random::bytes::<16>()?);
                deriver.derive(recipe, password, &salt).await?;
            }
        }
    }
    Ok(is_right)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use futures_executor::block_on;

    use super::*;

    fn check(saved: &str, password: &str) -> Result<bool, Failure> {
        block_on(is_right(&Here, saved, password))
    }

    /// Made by others: Better Auth, and the Argon2 of Node.
    #[test]
    fn accepts_the_ones_that_others_made() {
        for file in [
            include_str!("../../../tests/fixtures/passwords.json"),
            include_str!("../../../tests/fixtures/passwords_argon2.json"),
        ] {
            let all: Vec<(String, String)> = serde_json::from_str(file).unwrap();
            for (hash, password) in all {
                assert!(check(&hash, &password).unwrap(), "{password}");
                assert!(!check(&hash, &format!("{password} ")).unwrap());
            }
        }
    }

    #[test]
    fn accepts_its_own() {
        let saved = block_on(hash(&Here, "Una clave larga")).unwrap();
        assert!(saved.starts_with("$argon2id$v=19$"), "{saved}");
        assert_eq!(
            ARGON2ID,
            format!("$argon2id$v=19$m={MEMORY},t={PASSES},p=1$")
        );
        assert!(check(&saved, "Una clave larga").unwrap());
        assert_ne!(saved, block_on(hash(&Here, "Una clave larga")).unwrap());
        // Neither one that is broken, nor one with another cost.
        for wrong in ["damaged", "$argon2id$v=19$m=8,t=1,p=1$c2Fs$eA"] {
            assert!(check(wrong, "x").is_err());
        }
    }

    /// Writes down what it is asked.
    struct Listening(RefCell<Vec<Recipe>>);

    impl Deriver for Listening {
        fn derive<'a>(&'a self, recipe: Recipe, _: &'a str, _: &'a str) -> Derived<'a> {
            self.0.borrow_mut().push(recipe);
            Box::pin(async { Ok("key".into()) })
        }
    }

    #[test]
    fn works_the_same_whoever_it_is() {
        let new = format!("{ARGON2ID}c2Fs$key");
        for (hash, expected) in [
            (None, false),
            (Some("salt:key"), true),
            (Some("salt:other"), false),
            (Some(new.as_str()), true),
        ] {
            let deriver = Listening(RefCell::default());
            let answer = block_on(is_right_for(&deriver, hash, "x")).unwrap();
            assert_eq!(answer, expected, "{hash:?}");
            assert_eq!(
                deriver.0.into_inner(),
                [Recipe::Argon2id, Recipe::Scrypt],
                "{hash:?}"
            );
        }
    }
}

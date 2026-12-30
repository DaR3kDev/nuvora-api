//! What tells who somebody is, where they are or whom they owe is kept encrypted: with a copy of the database and
//! without the key, nobody can read it.

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::infrastructure::database::{Row, Value};
use crate::shared::Failure;
use crate::shared::utils::{hex, random};

/// How each encrypted one starts. The number would change with another way of doing it.
const MARK: &str = "enc1:";
/// The key is only for this, even if somebody uses the same text for something else.
const PURPOSE: &str = "nuvora personal data 1";
const HIDING: &str = "nuvora hidden keys 1";
/// Long enough to choose it at random every time.
const NONCE: usize = 24;

/// Where a text is kept. It is part of what is checked, so one cannot be moved to another column.
#[derive(Clone, Copy, Debug)]
pub enum Field {
    UserName,
    DebtPerson,
    DebtNote,
    PocketDescription,
    PocketNote,
    SessionAddress,
    SessionAgent,
}

impl Field {
    /// Changing one makes everything that is already saved there unreadable.
    fn name(self) -> &'static [u8] {
        match self {
            Self::UserName => b"auth_users.name",
            Self::DebtPerson => b"debts.person",
            Self::DebtNote => b"debts.note",
            Self::PocketDescription => b"pockets.description",
            Self::PocketNote => b"pocket_movements.note",
            Self::SessionAddress => b"auth_sessions.ip_address",
            Self::SessionAgent => b"auth_sessions.user_agent",
        }
    }
}

pub struct Cipher {
    sealer: XChaCha20Poly1305,
    hider: Hmac<Sha256>,
}

/// The ones from before are as they were typed, until they are saved again.
pub fn is_sealed(text: &str) -> bool {
    text.starts_with(MARK)
}

impl Cipher {
    pub fn new(secret: &str) -> Result<Self, Failure> {
        let broken = |_| Failure::Broken("Wrong data key".into());
        let secret =
            <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).map_err(broken)?;
        let key_for = |purpose: &str| {
            let whole = secret.clone().chain_update(purpose);
            whole.finalize().into_bytes()
        };
        Ok(Self {
            sealer: XChaCha20Poly1305::new_from_slice(&key_for(PURPOSE)).map_err(broken)?,
            hider: <Hmac<Sha256> as KeyInit>::new_from_slice(&key_for(HIDING)).map_err(broken)?,
        })
    }

    /// Always the same for a text, to find it again. Unlike a plain hash, nobody without the key can
    /// try all the addresses until one matches.
    pub fn hide(&self, text: &str) -> String {
        hex(&self
            .hider
            .clone()
            .chain_update(text)
            .finalize()
            .into_bytes())
    }

    /// Never the same twice, so nobody can tell which ones are equal.
    pub fn seal(&self, field: Field, text: &str) -> Result<String, Failure> {
        let nonce = random::bytes::<NONCE>()?;
        let payload = Payload {
            msg: text.as_bytes(),
            aad: field.name(),
        };
        let sealed = self
            .sealer
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| Failure::Broken(format!("{field:?} could not be encrypted")))?;
        let whole = [&nonce[..], &sealed].concat();
        Ok(format!("{MARK}{}", STANDARD_NO_PAD.encode(whole)))
    }

    pub fn open(&self, field: Field, text: &str) -> Result<String, Failure> {
        let Some(sealed) = text.strip_prefix(MARK) else {
            return Ok(text.into());
        };
        self.decrypt(field, sealed)
            .ok_or_else(|| Failure::Broken(format!("{field:?} does not open with this key")))
    }

    fn decrypt(&self, field: Field, sealed: &str) -> Option<String> {
        let whole = STANDARD_NO_PAD.decode(sealed).ok()?;
        let (nonce, sealed) = whole.split_first_chunk::<NONCE>()?;
        let payload = Payload {
            msg: sealed,
            aad: field.name(),
        };
        let text = self.sealer.decrypt(&XNonce::from(*nonce), payload).ok()?;
        String::from_utf8(text).ok()
    }

    /// Opens the columns in those places, in every row.
    pub fn open_rows(&self, rows: &mut [Row], fields: &[(usize, Field)]) -> Result<(), Failure> {
        for row in rows {
            for (place, field) in fields {
                if let Some(Value::Text(text)) = row.0.get_mut(*place) {
                    *text = self.open(*field, text)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_key_and_the_same_column_open_it() {
        let cipher = Cipher::new("una").unwrap();
        for text in ["", "José 😀", "enc1:no"] {
            let sealed = cipher.seal(Field::DebtPerson, text).unwrap();
            assert!(is_sealed(&sealed));
            assert_ne!(sealed, cipher.seal(Field::DebtPerson, text).unwrap());
            assert_eq!(cipher.open(Field::DebtPerson, &sealed).unwrap(), text);
            assert!(cipher.open(Field::DebtNote, &sealed).is_err());
            let other = Cipher::new("otra").unwrap();
            assert!(other.open(Field::DebtPerson, &sealed).is_err());
        }
    }

    #[test]
    fn a_changed_one_is_never_taken_for_good_nor_told() {
        let cipher = Cipher::new("una").unwrap();
        let sealed = cipher.seal(Field::DebtNote, "secreto").unwrap();
        let last = if sealed.ends_with('A') { "Q" } else { "A" };
        let changed = format!("{}{last}", &sealed[..sealed.len() - 1]);
        for wrong in [changed.as_str(), "enc1:", "enc1:AAAA", "enc1:ñ"] {
            let error = cipher.open(Field::DebtNote, wrong).unwrap_err();
            assert_eq!(error.to_string(), "DebtNote does not open with this key");
        }
    }

    #[test]
    fn what_is_hidden_depends_on_the_key() {
        let hide = |key: &str, text: &str| Cipher::new(key).unwrap().hide(text);
        assert_eq!(hide("una", "203.0.113.7"), hide("una", "203.0.113.7"));
        assert_ne!(hide("una", "203.0.113.7"), hide("una", "203.0.113.8"));
        assert_ne!(hide("una", "203.0.113.7"), hide("otra", "203.0.113.7"));
    }

    #[test]
    fn the_ones_from_before_can_still_be_read() {
        let cipher = Cipher::new("una").unwrap();
        assert_eq!(cipher.open(Field::UserName, "Ana").unwrap(), "Ana");
    }

    /// With another result, nobody could read what is already saved.
    #[test]
    fn what_is_already_saved_keeps_opening() {
        let sealed = include_str!("../../../tests/fixtures/sealed.txt").trim();
        let cipher = Cipher::new("0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(cipher.open(Field::UserName, sealed).unwrap(), "José");
    }
}

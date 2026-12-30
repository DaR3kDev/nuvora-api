use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// What is tried first against any account, here and in the rest of the world. Without accents.
const WORDS: &str =
    "password passw0rd contrasena contrasenia clave claves secreto admin administrador
qwerty qwertyui qwertyuiop asdfgh asdfghjk asdfghjkl zxcvbnm qazwsx qazwsxedc
1q2w3e 1q2w3e4r 1q2w3e4r5t 1qaz2wsx q1w2e3r4 qwer asdf abc abcd abcde qweasd qweasdzxc a
iloveyou teamo tequiero teamomucho amor amorcito mivida mimama princesa estrella corazon
welcome bienvenido hola holamundo letmein login usuario user test prueba master monkey dragon
football futbol baseball superman batman pokemon naruto sunshine shadow princess computer
internet samsung google facebook
colombia bogota medellin cali barranquilla cartagena nacional atleticonacional millonarios
americadecali deportivocali juniorbarranquilla santafe barcelona realmadrid
jesus jesucristo jesusteama dios diosesamor diosmio
nuvora nuvoraapp finanzas dinero ahorro";

/// Whether it is what is usually added to a word so that it is accepted.
fn is_ending(text: &str) -> bool {
    let text = text
        .strip_suffix(['!', '.', '*', '@', '#', '$'])
        .unwrap_or(text);
    let all = |digit| text.bytes().all(|byte| byte == digit);
    let is_year = text.len() == 4
        && (text.starts_with("19") || text.starts_with("20"))
        && text.bytes().all(|byte| byte.is_ascii_digit());
    text.len() <= 6 && all(b'1')
        || text.len() <= 4 && all(b'0')
        || is_year
        || text.len() <= 8 && "12345678".starts_with(text)
}

fn without_ending(text: &str) -> &str {
    text.char_indices()
        .map(|(place, _)| place)
        .find(|place| is_ending(&text[*place..]))
        .map_or(text, |place| &text[..place])
}

/// "abababab" and "12341234".
fn repeats(letters: &[char]) -> bool {
    (1..=4).any(|size| {
        letters.len() >= size * 2
            && letters.len().is_multiple_of(size)
            && letters.chunks(size).all(|chunk| chunk == &letters[..size])
    })
}

fn in_a_row(letters: &[char]) -> bool {
    let steps: Vec<i64> = letters
        .windows(2)
        .map(|pair| i64::from(u32::from(pair[1])) - i64::from(u32::from(pair[0])))
        .collect();
    steps
        .first()
        .is_some_and(|first| (-1..=1).contains(first) && steps.iter().all(|step| step == first))
}

/// Whether it is one of the passwords that whoever wants to get in tries first.
pub fn is_common(password: &str) -> bool {
    let text = password
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect::<String>()
        .to_lowercase();
    let letters: Vec<char> = text.chars().collect();
    let mut after_nine = letters.clone();
    // The zero goes after the nine, as on the keyboard.
    if let Some(last) = after_nine.last_mut().filter(|last| **last == '0') {
        *last = ':';
    }
    if repeats(&letters) || in_a_row(&letters) || in_a_row(&after_nine) || text == "0987654321" {
        return true;
    }
    let word = without_ending(&text);
    WORDS
        .split_whitespace()
        .any(|known| known == text || known == word)
}

#[cfg(test)]
mod tests {
    use super::is_common;

    #[test]
    fn answers_the_same_as_the_server_of_version_2() {
        for (password, common) in serde_json::from_str::<Vec<(String, bool)>>(include_str!(
            "../../../../tests/fixtures/common_passwords.json"
        ))
        .unwrap()
        {
            assert_eq!(is_common(&password), common, "{password}");
        }
    }
}

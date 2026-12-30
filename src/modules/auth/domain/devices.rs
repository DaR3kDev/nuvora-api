//! Where someone is signed in.

/// In order: most browsers also say that they are Chrome or Safari.
const BROWSERS: [(&[&str], &str); 6] = [
    (&["Edg/", "Edge/", "EdgA/", "EdgiOS/"], "Edge"),
    (&["OPR/", "Opera"], "Opera"),
    (&["SamsungBrowser/"], "Samsung Internet"),
    (&["Firefox/", "FxiOS/"], "Firefox"),
    (&["Chrome/", "CriOS/"], "Chrome"),
    (&["Safari/"], "Safari"),
];
const SYSTEMS: [(&[&str], &str); 7] = [
    (&["iPhone"], "iPhone"),
    (&["iPad"], "iPad"),
    (&["Android"], "Android"),
    (&["Windows"], "Windows"),
    (&["Macintosh", "Mac OS X"], "Mac"),
    (&["CrOS"], "Chromebook"),
    (&["Linux"], "Linux"),
];

fn find(names: &[(&[&str], &'static str)], text: &str) -> Option<&'static str> {
    names
        .iter()
        .find(|(marks, _)| marks.iter().any(|mark| text.contains(mark)))
        .map(|(_, name)| *name)
}

/// What a request says of the device it comes from, which never includes its model, and whether it
/// is a phone with the app.
pub fn describe(text: &str) -> (String, bool) {
    // What the app says: the libraries of each system that make its requests.
    if text.starts_with("okhttp/") {
        return ("App en Android".into(), true);
    }
    if text.contains("CFNetwork/") {
        return ("App en iPhone".into(), true);
    }
    let name = match (find(&BROWSERS, text), find(&SYSTEMS, text)) {
        (Some(browser), Some(system)) => format!("{browser} en {system}"),
        (Some(name), None) | (None, Some(name)) => name.into(),
        (None, None) => "Dispositivo desconocido".into(),
    };
    (name, false)
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn names_devices_like_the_server_of_version_2() {
        let cases: Vec<(String, String, bool)> =
            serde_json::from_str(include_str!("../../../../tests/fixtures/devices.json")).unwrap();
        for (text, name, is_app) in cases {
            assert_eq!(describe(&text), (name, is_app), "{text}");
        }
    }
}

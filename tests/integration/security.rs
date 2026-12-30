//! What protects every request, whatever it asks.

use crate::common::*;
use serde_json::json;

#[test]
fn every_answer_tells_the_browser_to_be_careful() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    for (path, status) in [
        ("/api/accounts", 200),
        ("/api/accounts/nada", 404),
        ("/api/nada", 404),
        ("/api/docs", 200),
        ("/api/openapi.json", 200),
    ] {
        let answer = server.send("GET", path, &[("cookie", &cookie)], "");
        assert_eq!(answer.status, status, "{path}");
        assert_eq!(header(&answer, "x-content-type-options"), Some("nosniff"));
        assert_eq!(header(&answer, "x-frame-options"), Some("DENY"));
        assert_eq!(
            header(&answer, "strict-transport-security"),
            Some("max-age=31536000")
        );
        let policy = header(&answer, "content-security-policy").unwrap();
        assert!(policy.starts_with("default-src 'none'"), "{path} {policy}");
        assert!(!policy.contains("script-src 'unsafe-inline'"), "{path}");
    }
    let accounts = server.send("GET", "/api/accounts", &[("cookie", &cookie)], "");
    assert_eq!(header(&accounts, "cache-control"), Some("no-store"));
}

#[test]
fn each_session_has_its_own_limit_of_requests() {
    let server = Server::new();
    let (ana, luis) = (
        cookie(&server.sign_up("ana")),
        cookie(&server.sign_up("luis")),
    );
    server.counter.seen.borrow_mut().clear();
    server.counter.max.set(3);
    let ask = |cookie: &str| server.send("GET", "/api/accounts", &[("cookie", cookie)], "");
    for _ in 0..3 {
        assert_eq!(ask(&ana).status, 200);
    }
    let answer = ask(&ana);
    assert_eq!(
        (answer.status, header(&answer, "retry-after")),
        (429, Some("60"))
    );
    assert!(json_of(&answer)["error"].is_string());
    assert_eq!(ask(&luis).status, 200);
    // Making up sessions does not give more requests: they count for the address.
    for place in 0..3 {
        let made_up = format!("__Secure-better-auth.session_token=inventada{place}.AAAA");
        assert_eq!(ask(&made_up).status, 401);
    }
    let answer = server.session("").1;
    assert_eq!(
        (answer.status, header(&answer, "x-retry-after")),
        (429, Some("60"))
    );
    // The keys of the sessions are not given to who counts.
    let token = ana.split_once('=').unwrap().1.split('.').next().unwrap();
    assert!(
        !server
            .counter
            .seen
            .borrow()
            .keys()
            .any(|sender| sender.contains(token))
    );
}

#[test]
fn only_the_app_and_our_pages_can_write() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    let body =
        json!({ "id": id(1), "name": "Banco", "type": "bank", "initialBalance": 0 }).to_string();
    let write = |headers: &[(&str, &str)]| {
        let mut all = vec![
            ("cookie", cookie.as_str()),
            ("content-type", "application/json"),
        ];
        all.extend(headers);
        server.send("POST", "/api/accounts", &all, &body)
    };
    let web = "https://app.nuvora.test";
    for right in [
        &[("expo-origin", "nuvora://")][..],
        &[
            ("origin", "https://nuvora.test"),
            ("sec-fetch-site", "same-origin"),
        ],
    ] {
        assert_eq!(write(right).status, 200, "{right:?}");
    }
    for wrong in [
        &[("origin", web), ("sec-fetch-site", "same-site")][..],
        &[("origin", "https://nuvora.test.otro.com")],
        &[("origin", "null")],
        // A page that leaves out where it comes from, or says that it is the app.
        &[("sec-fetch-site", "cross-site")],
        &[
            ("expo-origin", "nuvora://"),
            ("sec-fetch-site", "cross-site"),
        ],
    ] {
        assert_eq!(write(wrong).status, 403, "{wrong:?}");
    }
    let preflight = |from: &str| {
        let headers = [
            ("origin", from),
            ("access-control-request-method", "POST"),
            ("access-control-request-headers", "content-type"),
        ];
        let answer = server.send("OPTIONS", "/api/accounts", &headers, "");
        header(&answer, "access-control-allow-origin").map(str::to_owned)
    };
    assert_eq!(preflight(web), None);

    *server.web.borrow_mut() = vec![web.into()];
    let answer = write(&[("origin", web), ("sec-fetch-site", "same-site")]);
    assert_eq!(
        (
            answer.status,
            header(&answer, "access-control-allow-origin")
        ),
        (200, Some(web))
    );
    assert_eq!(
        header(&answer, "access-control-allow-credentials"),
        Some("true")
    );
    assert_eq!(preflight(web).as_deref(), Some(web));
    assert_eq!(preflight("https://otro.com"), None);
    assert_eq!(write(&[("origin", "https://otro.com")]).status, 403);
}

#[test]
fn nothing_tells_which_addresses_exist() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    for (method, path) in [
        ("GET", "/api/nada"),
        ("PUT", "/api/accounts"),
        ("GET", "/api/accounts/"),
    ] {
        let signed_in = [("cookie", cookie.as_str()), ("expo-origin", "nuvora://")];
        assert_eq!(server.send(method, path, &[], "").status, 401, "{path}");
        assert_eq!(
            server.send(method, path, &signed_in, "").status,
            404,
            "{path}"
        );
    }
    assert_eq!(server.send("GET", "/", &[], "").status, 404);
    assert_eq!(
        code(&server.send("GET", "nada", &[], "")),
        (404, "NOT_FOUND".into())
    );
}

#[test]
fn stops_who_guesses_with_a_copied_session() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let guess = |place: usize, password: &str| {
        // Each one from another address.
        *server.address.borrow_mut() = format!("198.51.100.{place}");
        let body = json!({ "password": password });
        server
            .as_user(&ana.cookie, "POST", "/api/auth/recovery-code", body)
            .status
    };
    for place in 0..20 {
        assert_eq!(guess(place, "no-es-esta-9"), 400);
    }
    assert_eq!(guess(20, PASSWORD), 429);
    server.now.set(START + 60 * MINUTE);
    assert_eq!(guess(21, PASSWORD), 200);
}

#[test]
fn without_a_session_nothing_large_is_read() {
    let server = Server::new();
    let answer = server.post(
        "sign-in/username",
        json!({ "username": "a".repeat(17_000), "password": "x" }),
    );
    assert_eq!(code(&answer), (413, "PAYLOAD_TOO_LARGE".into()));
}

#[test]
fn what_a_device_says_that_it_is_does_not_fill_the_database() {
    let server = Server::new();
    *server.agent.borrow_mut() = "x".repeat(9000);
    let answer = server.sign_up("ana");
    assert_eq!(answer.status, 200, "{}", answer.body);
    let agent = server.session(&cookie(&answer)).0["session"]["userAgent"].clone();
    assert_eq!(agent.as_str().unwrap().len(), 512);
    // Encrypted it is a little longer.
    let longest = "SELECT max(length(user_agent)) FROM auth_sessions";
    assert!(server.count(longest) < 800);
}

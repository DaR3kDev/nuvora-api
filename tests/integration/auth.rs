//! From signing up to signing out.

use crate::common::*;
use serde_json::{Value as Json, json};

#[test]
fn signs_up_and_out() {
    let server = Server::new();
    let answer = server.sign_up("ana");
    assert_eq!(answer.status, 200, "{}", answer.body);
    let written = header(&answer, "set-cookie").unwrap();
    assert!(written.starts_with("__Secure-better-auth.session_token="));
    assert!(written.ends_with("; Max-Age=604800; Path=/; HttpOnly; Secure; SameSite=Lax"));
    assert_eq!(
        server.count("SELECT count(*) FROM categories WHERE user_id IS NOT NULL"),
        9
    );

    let cookie = cookie(&answer);
    let (seen, answer) = server.session(&cookie);
    assert_eq!(seen["user"]["username"], "ana");
    assert_eq!(seen["user"]["createdAt"], "2025-12-29T09:20:00.000Z");
    assert_eq!(seen["session"]["userAgent"], "okhttp/5");
    assert_eq!(header(&answer, "cache-control"), Some("no-store"));
    assert!(header(&answer, "set-cookie").is_none());

    let headers = [("cookie", cookie.as_str()), ("expo-origin", "nuvora://")];
    let answer = server.send("POST", "sign-out", &headers, "");
    assert!(header(&answer, "set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(server.session(&cookie).0, Json::Null);
    assert_eq!(server.count("SELECT count(*) FROM auth_sessions"), 0);
}

#[test]
fn signing_in_forgets_the_sessions_that_ended_of_everybody() {
    let server = Server::new();
    server.sign_up("ana");
    server.sign_up("luis");
    server.now.set(START + 3 * DAY);
    let open = cookie(&server.sign_in("ana", PASSWORD));
    server.now.set(START + 8 * DAY);
    server.sign_in("ana", PASSWORD);
    // The ones of the first day ended, also the one of luis, who did not come back.
    let of = |name: &str| {
        server.count(&format!(
            "SELECT count(*) FROM auth_sessions s JOIN auth_users u ON u.id = s.user_id
             WHERE u.username = '{name}'"
        ))
    };
    assert_eq!((of("ana"), of("luis")), (2, 0));
    assert_eq!(server.session(&open).0["user"]["username"], "ana");
}

#[test]
fn nobody_receives_the_records_without_owner() {
    let server = Server::new();
    let old =
        "INSERT INTO categories (id, name, type, icon) VALUES ('old', 'Vieja', 'expense', 'other');
        INSERT INTO accounts (id, name, type) VALUES ('old', 'Vieja', 'cash');
        INSERT INTO transactions (id, account_id, type, amount, category_id, date)
            VALUES ('old', 'old', 'expense', 1000, 'old', '2026-01-01')";
    server.db.0.borrow().execute_batch(old).unwrap();
    server.sign_up("ana");
    server.sign_up("luis");
    for table in ["categories", "accounts", "transactions"] {
        let left = format!("SELECT count(*) FROM {table} WHERE user_id IS NULL");
        assert_eq!(server.count(&left), 1, "{table}");
    }
    // Each one starts with the same categories.
    for name in ["ana", "luis"] {
        let own = format!(
            "SELECT count(*) FROM categories c JOIN auth_users u ON u.id = c.user_id WHERE u.username = '{name}'"
        );
        assert_eq!(server.count(&own), 9, "{name}");
    }
}

#[test]
fn keeps_the_new_passwords_with_argon2_and_accepts_the_old_ones() {
    let server = Server::new();
    server.sign_up("ana");
    let new = "SELECT count(*) FROM auth_credentials WHERE password LIKE '$argon2id$%'";
    assert_eq!(server.count(new), 1);
    // As version 2 keeps them.
    let old: Vec<(String, String)> =
        serde_json::from_str(include_str!("../fixtures/passwords.json")).unwrap();
    let (hash, password) = &old[0];
    let text = format!("UPDATE auth_credentials SET password = '{hash}'");
    server.db.0.borrow().execute_batch(&text).unwrap();
    assert_eq!(server.sign_in("ana", PASSWORD).status, 401);
    let answer = server.sign_in("ana", password);
    assert_eq!(answer.status, 200, "{}", answer.body);
    // Version 2 could not read another one, so it stays until the person changes it.
    assert_eq!(server.count(new), 0);
    let change = json!({ "currentPassword": password, "newPassword": PASSWORD });
    let answer = server.as_user(
        &cookie(&answer),
        "POST",
        "/api/auth/change-password",
        change,
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(server.count(new), 1);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
}

#[test]
fn nobody_is_asked_for_an_email() {
    let server = Server::new();
    server.sign_up("ana");
    // The app that people already have sends one. It is not kept.
    let input =
        json!({ "name": "Eva", "username": "eva", "email": "ana@casa.co", "password": PASSWORD });
    assert_eq!(server.post("sign-up/email", input).status, 200);
    let input = json!({ "email": "ana@casa.co", "password": PASSWORD });
    assert_eq!(server.post("sign-in/email", input).status, 404);
    // Without a username there would be no way to come back.
    let input = json!({ "name": "Leo", "email": "leo@casa.co", "password": PASSWORD });
    let answer = server.post("sign-up/email", input);
    assert_eq!(code(&answer), (400, "VALIDATION_ERROR".into()));
}

#[test]
fn signs_in_without_minding_capitals_or_accents() {
    let server = Server::new();
    server.sign_up("jose");
    assert_eq!(server.sign_in(" José ", PASSWORD).status, 200);
    // Nothing tells whether a user exists.
    let wrong = server.sign_in("jose", "otra-clave-9");
    let nobody = server.sign_in("nadie", "otra-clave-9");
    assert_eq!(code(&wrong), (401, "INVALID_USERNAME_OR_PASSWORD".into()));
    assert_eq!(wrong.body, nobody.body);
    assert!(header(&wrong, "set-cookie").is_none());
}

#[test]
fn does_not_accept_a_session_that_it_did_not_sign() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    let (name, value) = cookie.split_once('=').unwrap();
    let token = value.split('.').next().unwrap();
    for forged in [
        format!("{name}={token}"),
        format!("{name}={token}."),
        format!("{name}={token}.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA%3D"),
        format!("{name}=x{value}"),
        // Without the secure name it could come from another connection.
        cookie.replace("__Secure-", ""),
        "' OR 1=1 --".into(),
    ] {
        assert_eq!(server.session(&forged).0, Json::Null, "{forged}");
    }
    assert_ne!(server.session(&format!("other=1; {cookie}")).0, Json::Null);
}

#[test]
fn a_session_lasts_while_it_is_used() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    server.now.set(START + 6 * DAY);
    let (seen, answer) = server.session(&cookie);
    assert_eq!(seen["user"]["username"], "ana");
    assert!(header(&answer, "set-cookie").is_some());
    server.now.set(START + 12 * DAY);
    assert_ne!(server.session(&cookie).0, Json::Null);
    server.now.set(START + 19 * DAY + 1);
    let (seen, answer) = server.session(&cookie);
    assert_eq!(seen, Json::Null);
    assert!(header(&answer, "set-cookie").unwrap().contains("Max-Age=0"));
}

#[test]
fn stops_who_guesses_from_one_address() {
    let server = Server::new();
    server.sign_up("ana");
    for _ in 0..10 {
        assert_eq!(server.sign_in("ana", "no-es-esta-9").status, 401);
    }
    let answer = server.sign_in("ana", PASSWORD);
    assert_eq!(
        (answer.status, header(&answer, "x-retry-after")),
        (429, Some("300"))
    );
    assert_eq!(header(&answer, "retry-after"), Some("300"));
    // Going on does not make it longer.
    server.now.set(START + 4 * MINUTE);
    assert_eq!(
        header(&server.sign_in("ana", PASSWORD), "x-retry-after"),
        Some("60")
    );
    server.now.set(START + 5 * MINUTE);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
}

#[test]
fn who_already_has_to_wait_does_not_leave_the_user_out() {
    let server = Server::new();
    server.sign_up("ana");
    for _ in 0..40 {
        server.sign_in("ana", "no-es-esta-9");
    }
    *server.address.borrow_mut() = "198.51.100.9".into();
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
}

#[test]
fn stops_who_guesses_from_many_addresses_but_not_the_owner() {
    let server = Server::new();
    server.sign_up("ana");
    for place in 0..20 {
        *server.address.borrow_mut() = format!("198.51.100.{place}");
        assert_eq!(server.sign_in("ana", "no-es-esta-9").status, 401);
    }
    *server.address.borrow_mut() = "198.51.100.99".into();
    assert_eq!(
        code(&server.sign_in("ana", PASSWORD)),
        (429, "TOO_MANY_ATTEMPTS".into())
    );
    // From home, where they are already signed in.
    *server.address.borrow_mut() = "203.0.113.7".into();
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
    *server.address.borrow_mut() = "198.51.100.98".into();
    assert_eq!(server.sign_in("ana", "no-es-esta-9").status, 401);
}

#[test]
fn a_whole_home_is_one_address() {
    let server = Server::new();
    for place in 0..10 {
        *server.address.borrow_mut() = format!("2001:db8:1:2::{place}");
        assert_eq!(
            server
                .sign_in(&format!("nadie{place}"), "no-es-esta-9")
                .status,
            401
        );
    }
    *server.address.borrow_mut() = "2001:db8:1:2:ffff::1".into();
    assert_eq!(server.sign_in("nadie", "no-es-esta-9").status, 429);
    *server.address.borrow_mut() = "2001:db8:1:3::1".into();
    assert_eq!(server.sign_in("nadie", "no-es-esta-9").status, 401);
}

#[test]
fn says_why_an_account_was_not_created() {
    let server = Server::new();
    server.sign_up("ana");
    let ask = |username: &str, password: &str| {
        code(&server.post(
            "sign-up/email",
            json!({ "name": "Ana", "username": username, "password": password }),
        ))
    };
    assert_eq!(
        ask("ANA", PASSWORD),
        (400, "USERNAME_IS_ALREADY_TAKEN".into())
    );
    assert_eq!(ask("otra", "clave2024"), (400, "COMMON_PASSWORD".into()));
    assert_eq!(ask("otra", "xk-9q"), (400, "PASSWORD_TOO_SHORT".into()));
    assert_eq!(
        ask("otra", &"xk-9q".repeat(30)),
        (400, "PASSWORD_TOO_LONG".into())
    );
    for short in ["o", "o  ", "o\u{301}\u{301}"] {
        assert_eq!(ask(short, PASSWORD), (400, "USERNAME_TOO_SHORT".into()));
    }
    assert_eq!(
        ask("con espacio", PASSWORD),
        (400, "INVALID_USERNAME".into())
    );
    assert_eq!(server.count("SELECT count(*) FROM auth_users"), 1);
}

#[test]
fn another_page_cannot_write() {
    let server = Server::new();
    let json = ("content-type", "application/json");
    let body = json!({ "username": "ana", "password": PASSWORD }).to_string();
    let send = |headers: &[(&str, &str)]| {
        server
            .send("POST", "sign-in/username", headers, &body)
            .status
    };
    assert_eq!(send(&[json, ("origin", "https://otra.test")]), 403);
    assert_eq!(send(&[json, ("origin", "null")]), 403);
    assert_eq!(send(&[json, ("cookie", "a=b")]), 403);
    assert_eq!(
        send(&[
            ("content-type", "text/plain"),
            ("origin", "https://nuvora.test")
        ]),
        415
    );
    assert_eq!(send(&[json, ("origin", "https://nuvora.test")]), 401);
    assert_eq!(server.send("GET", "sign-in/username", &[], "").status, 404);
    assert_eq!(
        server
            .post(
                "sign-in/username",
                json!({ "username": ["ana"], "password": 1 })
            )
            .status,
        400
    );
}

#[test]
fn changes_only_what_was_sent() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let change = |body| code(&server.as_user(&ana, "POST", "update-user", body));
    let ok = (200, String::new());
    assert_eq!(
        change(json!({ "name": "Ana María", "image": "symbol:fox" })),
        ok
    );
    assert_eq!(change(json!({ "username": "Ána.M", "monthStart": 15 })), ok);
    let user = &server.session(&ana).0["user"];
    assert_eq!(
        [&user["name"], &user["username"], &user["image"]],
        ["Ana María", "ana.m", "symbol:fox"]
    );
    assert_eq!(user["monthStart"], 15);
    // Back to the initial.
    assert_eq!(change(json!({ "image": null })), ok);
    assert_eq!(server.session(&ana).0["user"]["image"], Json::Null);
    assert_eq!(server.session(&ana).0["user"]["name"], "Ana María");
    // Their own name is not taken.
    assert_eq!(change(json!({ "username": "ana.m" })), ok);

    server.sign_up("luis");
    for (body, expected) in [
        (json!({ "username": "LUIS" }), "USERNAME_IS_ALREADY_TAKEN"),
        (json!({ "username": "" }), "USERNAME_TOO_SHORT"),
        (json!({ "name": " " }), "INVALID_USER"),
        (
            json!({ "image": "https://otra.test/a.png" }),
            "INVALID_USER",
        ),
        (json!({ "image": "symbol:nada" }), "INVALID_USER"),
        (json!({ "monthStart": 32 }), "VALIDATION_ERROR"),
        (json!({ "email": "a@casa.co" }), "NO_CHANGES"),
        (json!({ "emailVerified": true }), "NO_CHANGES"),
    ] {
        assert_eq!(change(body.clone()), (400, expected.into()), "{body}");
    }
    let nobody = server.post("update-user", json!({ "name": "x" }));
    assert_eq!(code(&nobody), (401, "UNAUTHORIZED".into()));
}

#[test]
fn a_new_password_closes_the_other_devices() {
    let server = Server::new();
    let phone = cookie(&server.sign_up("ana"));
    let laptop = cookie(&server.sign_in("ana", PASSWORD));
    let luis = cookie(&server.sign_up("luis"));
    let change = |current: &str, next: &str| {
        let body =
            json!({ "currentPassword": current, "newPassword": next, "revokeOtherSessions": true });
        server.as_user(&phone, "POST", "change-password", body)
    };
    assert_eq!(
        code(&change("no-es-esta", "otra-clave-9")),
        (400, "INVALID_PASSWORD".into())
    );
    assert_eq!(
        code(&change(PASSWORD, "clave2024")),
        (400, "COMMON_PASSWORD".into())
    );
    assert_ne!(server.session(&laptop).0, Json::Null);

    let answer = change(PASSWORD, "otra-clave-9");
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_ne!(server.session(&cookie(&answer)).0, Json::Null);
    for closed in [&phone, &laptop] {
        assert_eq!(server.session(closed).0, Json::Null);
    }
    assert_ne!(server.session(&luis).0, Json::Null);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 401);
    assert_eq!(server.sign_in("ana", "otra-clave-9").status, 200);
    assert_eq!(server.sign_in("luis", PASSWORD).status, 200);
}

#[test]
fn a_phone_left_open_is_not_enough_to_guess_the_password() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let ask = |password: &str| {
        server
            .as_user(
                &ana,
                "POST",
                "recovery-code",
                json!({ "password": password }),
            )
            .status
    };
    for _ in 0..10 {
        assert_eq!(ask("no-es-esta"), 400);
    }
    assert_eq!(ask(PASSWORD), 429);
}

#[test]
fn a_recovery_code_works_once() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let answer = server.as_user(
        &ana,
        "POST",
        "recovery-code",
        json!({ "password": PASSWORD }),
    );
    let first = json_of(&answer)["code"].as_str().unwrap().to_owned();
    // Only its hash is saved.
    let saved = format!("SELECT count(*) FROM auth_recovery_codes WHERE hash LIKE '%{first}%'");
    assert_eq!(server.count(&saved), 0);

    let recover = |user: &str, code: &str, password: &str| {
        let body = json!({ "user": user, "code": code, "password": password });
        server.post("sign-in/recovery", body)
    };
    let wrong = "0000-0000-0000-0000";
    for answer in [
        recover("ana", wrong, "otra-clave-9"),
        recover("nadie", &first, "otra-clave-9"),
    ] {
        assert_eq!(code(&answer), (401, "INVALID_RECOVERY_CODE".into()));
    }
    assert_eq!(recover("ana", "123", "otra-clave-9").status, 400);
    assert_eq!(
        code(&recover("ana", &first, "clave2024")),
        (400, "COMMON_PASSWORD".into())
    );
    assert_ne!(server.session(&ana).0, Json::Null);

    let answer = recover(
        " Ana ",
        &first.to_lowercase().replace('-', ""),
        "otra-clave-9",
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    let next = json_of(&answer)["code"].as_str().unwrap().to_owned();
    assert_ne!(next, first);
    assert_ne!(server.session(&cookie(&answer)).0, Json::Null);
    assert_eq!(server.session(&ana).0, Json::Null);
    assert_eq!(server.count("SELECT count(*) FROM auth_sessions"), 1);
    assert_eq!(server.sign_in("ana", "otra-clave-9").status, 200);

    assert_eq!(recover("ana", &first, "tercera-clave-9").status, 401);
    assert_eq!(recover("ana@casa.co", &next, "tercera-clave-9").status, 401);
    assert_eq!(recover("ANA", &next, "tercera-clave-9").status, 200);
}

/// Whoever knew the old password could have made one, and would come back with it.
#[test]
fn a_new_password_cancels_the_recovery_code() {
    let server = Server::new();
    let new_code = |cookie: &str, password: &str| {
        let body = json!({ "password": password });
        let answer = server.as_user(cookie, "POST", "recovery-code", body);
        json_of(&answer)["code"].as_str().unwrap().to_owned()
    };
    let recover = |user: &str, code: &str| {
        let body = json!({ "user": user, "code": code, "password": "tercera-clave-9" });
        server.post("sign-in/recovery", body).status
    };
    let luis = cookie(&server.sign_up("luis"));
    let of_luis = new_code(&luis, PASSWORD);
    // Whether the other sessions are closed or not.
    for (user, closes) in [("ana", true), ("eva", false)] {
        let person = cookie(&server.sign_up(user));
        let old = new_code(&person, PASSWORD);
        let change = |current: &str| {
            let body = json!({
                "currentPassword": current, "newPassword": "otra-clave-9", "revokeOtherSessions": closes,
            });
            server.as_user(&person, "POST", "change-password", body)
        };
        // One that fails cancels nothing.
        assert_eq!(change("no-es-esta").status, 400);
        let codes = "SELECT count(*) FROM auth_recovery_codes";
        assert_eq!(server.count(codes), 2, "{user}");
        assert_eq!(change(PASSWORD).status, 200);
        assert_eq!(recover(user, &old), 401, "{user}");

        let inside = cookie(&server.sign_in(user, "otra-clave-9"));
        let next = new_code(&inside, "otra-clave-9");
        assert_eq!(recover(user, &next), 200, "{user}");
        server.db.0.borrow().execute_batch("DELETE FROM auth_recovery_codes WHERE user_id <> (SELECT id FROM auth_users WHERE username = 'luis')").unwrap();
    }
    assert_eq!(recover("luis", &of_luis), 200);
}

/// Two requests with the same code: both find it, and then one is faster.
#[test]
fn a_code_used_twice_at_once_changes_the_password_once() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let answer = server.as_user(
        &ana,
        "POST",
        "recovery-code",
        json!({ "password": PASSWORD }),
    );
    let used = json_of(&answer)["code"].as_str().unwrap().to_owned();
    // Between the two trips of the slow one, the code changes.
    server
        .db
        .0
        .borrow()
        .execute_batch(
            "CREATE TRIGGER faster BEFORE UPDATE OF hash ON auth_recovery_codes WHEN OLD.hash <> 'taken'
             BEGIN UPDATE auth_recovery_codes SET hash = 'taken' WHERE user_id = OLD.user_id; SELECT RAISE(IGNORE); END",
        )
        .unwrap();
    let body = json!({ "user": "ana", "code": used, "password": "otra-clave-9" });
    assert_eq!(server.post("sign-in/recovery", body).status, 401);
    assert_ne!(server.session(&ana).0, Json::Null);
    assert_eq!(server.count("SELECT count(*) FROM auth_sessions"), 1);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
}

#[test]
fn closes_devices_of_its_own_user_only() {
    let server = Server::new();
    let phone = cookie(&server.sign_up("ana"));
    let laptop = cookie(&server.sign_in("ana", PASSWORD));
    let luis = cookie(&server.sign_up("luis"));
    // As the app of version 2 asks: without saying where from.
    let ask = |cookie: &str, method: &str, id: &str| {
        let path = format!("/api/devices{id}");
        server.send(method, &path, &[("cookie", cookie)], "")
    };
    let list = json_of(&ask(&phone, "GET", ""));
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["current"], true);
    assert_eq!(
        list[1],
        json!({ "id": list[1]["id"], "name": "App en Android", "isApp": true, "current": false, "since": START, "lastUsed": START })
    );
    let here = format!("/{}", list[0]["id"].as_str().unwrap());
    let other = format!("/{}", list[1]["id"].as_str().unwrap());

    assert_eq!(ask(&luis, "DELETE", &other).status, 404);
    assert_ne!(server.session(&laptop).0, Json::Null);
    assert_eq!(ask(&phone, "DELETE", &here).status, 400);
    assert_eq!(ask(&phone, "DELETE", &other).status, 200);
    assert_eq!(server.session(&laptop).0, Json::Null);
    assert_eq!(ask(&laptop, "GET", "").status, 401);
    assert_eq!(ask(&laptop, "DELETE", "").status, 401);
    assert_eq!(ask(&laptop, "DELETE", &here).status, 401);

    let tablet = cookie(&server.sign_in("ana", PASSWORD));
    assert_eq!(ask(&phone, "DELETE", "").status, 200);
    assert_eq!(server.session(&tablet).0, Json::Null);
    for open in [&phone, &luis] {
        assert_ne!(server.session(open).0, Json::Null);
    }
    let elsewhere = [("cookie", phone.as_str()), ("origin", "https://otra.test")];
    let answer = server.send("DELETE", "/api/devices", &elsewhere, "");
    assert_eq!(answer.status, 403);
}

#[test]
fn deletes_everything_of_one_user_and_nothing_of_another() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let luis = cookie(&server.sign_up("luis"));
    for cookie in [&ana, &luis] {
        server.as_user(
            cookie,
            "POST",
            "recovery-code",
            json!({ "password": PASSWORD }),
        );
    }
    // One record of each kind for both, all pointing to each other.
    server
        .db
        .0
        .borrow()
        .execute_batch(include_str!("../fixtures/one_of_each.sql"))
        .unwrap();
    let tables: Vec<String> = {
        let db = server.db.0.borrow();
        let mut query = db
            .prepare("SELECT m.name FROM sqlite_schema m, pragma_table_info(m.name) c WHERE m.type = 'table' AND c.name = 'user_id'")
            .unwrap();
        query
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let owned = |name: &str| {
        let count = |table: &String| {
            server.count(&format!("SELECT count(*) FROM {table} WHERE user_id IN (SELECT id FROM auth_users WHERE username = '{name}')"))
        };
        tables.iter().map(count).collect::<Vec<_>>()
    };
    let before = owned("luis");
    // A table that is added later has to be here too.
    assert!(
        before.iter().all(|count| *count > 0),
        "{tables:?} {before:?}"
    );
    assert_eq!(owned("ana"), before);

    let delete = |password: &str| {
        server.as_user(&ana, "POST", "delete-user", json!({ "password": password }))
    };
    assert_eq!(delete("no-es-esta").status, 400);
    let nothing = server.as_user(&ana, "POST", "delete-user", json!({}));
    assert_eq!(nothing.status, 400);
    assert_eq!(owned("ana"), before);

    let answer = delete(PASSWORD);
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(server.count("SELECT count(*) FROM auth_users"), 1);
    assert_eq!(owned("luis"), before);
    for (table, count) in tables.iter().zip(&before) {
        assert_eq!(
            server.count(&format!("SELECT count(*) FROM {table}")),
            *count,
            "{table}"
        );
    }
    assert_eq!(server.session(&ana).0, Json::Null);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 401);
}

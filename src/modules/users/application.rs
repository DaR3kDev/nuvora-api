use super::domain::{Changes, User, UserError, check_length, check_new_password};
use super::infrastructure as store;
use crate::infrastructure::database::{Database, Statement, transaction::Who};
use crate::infrastructure::security::password;
use crate::modules::Done;
use crate::modules::auth::Door;
use crate::modules::auth::domain::attempts::{PASSWORD, USER, user_key};
use crate::modules::auth::domain::session::Session;
use crate::modules::auth::infrastructure as sessions;

/// Somebody whose password was right a moment ago.
pub struct Confirmed {
    pub user: User,
    hash: String,
}

/// Who has a session, once their password was right. Its attempts are counted like the ones to sign
/// in: whoever finds a phone open could guess here.
pub async fn confirm<D: Database>(door: &Door<'_, D>, token: &str, typed: &str) -> Done<Confirmed> {
    let (key, now) = (door.cipher.hide(&door.client.key()), door.now);
    let session_key = door.cipher.hide(&user_key(token));
    let answers = door
        .db
        .run(vec![
            sessions::forget_attempts(now),
            sessions::count_attempt(&key, &PASSWORD, now),
            // Whoever copied a session could guess from many addresses.
            sessions::count_attempt_from(&key, &PASSWORD, &session_key, &USER, now),
            sessions::select(token, now),
            store::select_password(token),
        ])
        .await?;
    PASSWORD.check(sessions::read_attempts(&answers[1])?, now)?;
    USER.check(sessions::read_attempts(&answers[2])?, now)?;
    let (_, user) = sessions::read(&answers[3], token, door.cipher)?.ok_or(UserError::SignedOut)?;
    check_length(typed)?;
    let hash = answers[4].first().ok_or(UserError::NoPassword)?;
    let hash = hash.text(0)?.to_owned();
    if !password::is_right(door.deriver, &hash, typed).await? {
        return Err(UserError::WrongPassword.into());
    }
    Ok(Confirmed { user, hash })
}

/// Writes what somebody confirmed with their password. Checking it is slow, and in the meantime the
/// owner could have changed it or closed this session: then nothing is written.
pub async fn finish<D: Database>(
    door: &Door<'_, D>,
    token: &str,
    confirmed: &Confirmed,
    statements: Vec<Statement>,
) -> Done<()> {
    let who = Who {
        token: token.into(),
        now: door.now,
    };
    let look = vec![store::select_confirmed(&who, &confirmed.hash)];
    // Nobody else writes between the two trips.
    let mut stream = D::Stream::default();
    let is_confirmed = match door.db.step(&mut stream, look, false).await {
        Ok(answers) => !answers[0].is_empty(),
        Err(error) => {
            door.db.undo(stream).await;
            return Err(error.into());
        }
    };
    if !is_confirmed {
        door.db.undo(stream).await;
        return Err(UserError::SignedOut.into());
    }
    door.db.step(&mut stream, statements, true).await?;
    Ok(())
}

pub async fn update<D: Database>(door: &Door<'_, D>, token: &str, changes: &Changes) -> Done<()> {
    let who = Who {
        token: token.into(),
        now: door.now,
    };
    let update = store::update(&who, changes, door.cipher)?;
    let changed = door.db.run(vec![update]).await.map_err(|error| {
        if error.repeats("auth_users.username") {
            UserError::UsernameTaken.into()
        } else {
            crate::shared::Failure::from(error)
        }
    })?;
    if changed[0].is_empty() {
        return Err(UserError::SignedOut.into());
    }
    Ok(())
}

/// Closing the other sessions gives a new one for this device too, in case somebody had copied the
/// one it had. The recovery code stops working: whoever knew the old password could have made it.
pub async fn change_password<D: Database>(
    door: &Door<'_, D>,
    token: &str,
    current: &str,
    new: &str,
    closes_others: bool,
) -> Done<(User, Option<Session>)> {
    check_new_password(new)?;
    let confirmed = confirm(door, token, current).await?;
    let user = &confirmed.user;
    let hash = password::hash(door.deriver, new).await?;
    let mut statements = vec![
        store::save_password(&user.id, &hash, door.now),
        sessions::forget_code(&user.id),
    ];
    let mut session = None;
    if closes_others {
        let new = Session::new(&door.client, &user.id, door.now)?;
        statements.push(sessions::delete_all(&user.id));
        statements.push(sessions::insert(&new, door.cipher)?);
        session = Some(new);
    }
    finish(door, token, &confirmed, statements).await?;
    Ok((confirmed.user, session))
}

/// The user and everything they recorded: all of it or nothing. There is no way back.
pub async fn delete<D: Database>(door: &Door<'_, D>, token: &str, typed: &str) -> Done<()> {
    let confirmed = confirm(door, token, typed).await?;
    let delete = store::delete(&confirmed.user.id);
    finish(door, token, &confirmed, delete).await
}

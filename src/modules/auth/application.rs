use super::Door;
use super::domain::attempts::{PASSWORD, SIGN_UP, USER, user_key};
use super::domain::recovery_code::{self, hash_of, new_code};
use super::domain::session::Session;
use super::domain::{AuthError, devices::describe};
use super::infrastructure as store;
use crate::infrastructure::database::Database;
use crate::infrastructure::security::cipher::Field;
use crate::infrastructure::security::password;
use crate::modules::Done;
use crate::modules::users::application::{confirm, finish};
use crate::modules::users::domain::{
    User, UserError, check_both_lengths, check_length, check_new_password, check_new_username,
    check_not_common, check_username, fold, is_name,
};
use crate::modules::users::infrastructure::{plain_name, seal_name};
use crate::shared::Failure;
use crate::shared::utils::random;

pub async fn sign_in_with_username<D: Database>(
    door: &Door<'_, D>,
    username: &str,
    typed: &str,
) -> Done<(Session, User)> {
    let (db, now) = (door.db, door.now);
    let name = fold(username);
    let key = door.cipher.hide(&door.client.key());
    let user_key = door.cipher.hide(&user_key(&name));
    let answers = db
        .run(vec![
            store::forget_attempts(now),
            store::count_attempt(&key, &PASSWORD, now),
            // A user who does not exist is counted too, or the answer would tell who does.
            store::count_attempt_from(&key, &PASSWORD, &user_key, &USER, now),
            store::select_addresses(&name, now),
            store::select_user(&name),
        ])
        .await?;
    PASSWORD.check(store::read_attempts(&answers[1])?, now)?;
    let by_user = USER.check(store::read_attempts(&answers[2])?, now);
    // Whoever is already inside from there can go on: nobody far away can leave them out.
    if by_user.is_err() && !store::is_known(&answers[3], &door.client, door.cipher) {
        return Err(AuthError::UserLocked.into());
    }
    if username.is_empty() || typed.is_empty() {
        return Err(AuthError::WrongUsernameOrPassword.into());
    }
    check_username(username).map_err(AuthError::ImpossibleUsername)?;
    check_length(typed)?;

    let found = answers[4].first();
    let found = found.map(|row| store::read_user(row, door.cipher));
    let found = found.transpose()?;
    let hash = found.as_ref().and_then(|(_, hash)| *hash);
    let is_right = password::is_right_for(door.deriver, hash, typed).await?;
    let Some((user, Some(hash))) = found.filter(|_| is_right) else {
        return Err(AuthError::WrongUsernameOrPassword.into());
    };
    let session = Session::new(&door.client, &user.id, now)?;
    // Whoever got in was right: the next mistakes start again from zero.
    let answers = db
        .run(vec![
            store::insert_confirmed(&session, hash, door.cipher)?,
            store::forget_attempts_of(&user_key),
            store::forget_ended(now),
        ])
        .await?;
    // The owner changed the password while this one was being checked.
    if answers[0].is_empty() {
        return Err(AuthError::WrongUsernameOrPassword.into());
    }
    Ok((session, user))
}

pub struct NewUser {
    pub name: String,
    pub username: String,
    pub password: String,
}

pub async fn sign_up<D: Database>(door: &Door<'_, D>, input: NewUser) -> Done<(Session, User)> {
    let (db, now) = (door.db, door.now);
    let username = fold(&input.username);
    let answers = db
        .run(vec![
            store::forget_attempts(now),
            store::count_attempt(&door.cipher.hide(&door.client.key()), &SIGN_UP, now),
            store::select_taken(&username),
        ])
        .await?;
    SIGN_UP.check(store::read_attempts(&answers[1])?, now)?;
    check_not_common(&input.password)?;
    check_new_username(&input.username)?;
    check_both_lengths(&input.password)?;
    if !is_name(&input.name) {
        return Err(UserError::InvalidUser.into());
    }
    if !answers[2].is_empty() {
        return Err(UserError::UsernameTaken.into());
    }

    let user = User {
        id: random::id()?,
        name: input.name,
        username: Some(username),
        image: None,
        month_start: 1,
        created_at: now,
        updated_at: now,
    };
    let session = Session::new(&door.client, &user.id, now)?;
    let hash = password::hash(door.deriver, &input.password).await?;
    let mut statements = store::insert_user(&user, &hash, door.cipher)?;
    statements.push(store::insert(&session, door.cipher)?);
    // Two people asking for the same name at once: only one gets it.
    db.run(statements).await.map_err(|error| {
        if error.repeats("auth_users.username") {
            UserError::UsernameTaken.into()
        } else {
            Failure::from(error)
        }
    })?;
    Ok((session, user))
}

/// Who is asking, and whether the session was renewed. It always looks in the database, so one
/// closed from another device ends now.
pub async fn session<D: Database>(
    door: &Door<'_, D>,
    token: &str,
) -> Done<Option<(Session, User, bool)>> {
    let answers = door.db.run(vec![store::select(token, door.now)]).await?;
    let Some((mut session, user)) = store::read(&answers[0], token, door.cipher)? else {
        return Ok(None);
    };
    let is_renewed = session.renew(door.now);
    let mut writes = vec![];
    if is_renewed {
        writes.push(store::renew(&session, door.cipher)?);
    }
    if let Some(name) = plain_name(&answers[0][0])? {
        writes.push(seal_name(&user.id, name, door.cipher)?);
    }
    if !writes.is_empty() {
        door.db.run(writes).await?;
    }
    Ok(Some((session, user, is_renewed)))
}

pub async fn sign_out<D: Database>(door: &Door<'_, D>, token: &str) -> Done<()> {
    door.db.run(vec![store::delete(token)]).await?;
    Ok(())
}

/// Gives a new code, which replaces the previous one.
pub async fn new_recovery_code<D: Database>(
    door: &Door<'_, D>,
    token: &str,
    typed: &str,
) -> Done<String> {
    let confirmed = confirm(door, token, typed).await?;
    let code = new_code()?;
    let save = store::save_code(&confirmed.user.id, &hash_of(&code), door.now);
    finish(door, token, &confirmed, vec![save]).await?;
    Ok(code)
}

/// Changes the password, closes every session, opens one here and gives the next code.
pub async fn recover<D: Database>(
    door: &Door<'_, D>,
    name: &str,
    code: &str,
    new: &str,
) -> Done<(Session, String)> {
    let (db, now) = (door.db, door.now);
    let name = name.trim();
    if name.is_empty() {
        return Err(AuthError::ImpossibleRecoveryCode.into());
    }
    recovery_code::check(code)?;
    check_new_password(new)?;
    let used = hash_of(code);
    let answers = db
        .run(vec![
            store::forget_attempts(now),
            store::count_attempt(&door.cipher.hide(&door.client.key()), &PASSWORD, now),
            store::select_by_code(&fold(name), &used),
        ])
        .await?;
    PASSWORD.check(store::read_attempts(&answers[1])?, now)?;
    let user = answers[2].first().ok_or(AuthError::WrongRecoveryCode)?;

    let next = new_code()?;
    let session = Session::new(&door.client, user.text(0)?, now)?;
    let password = password::hash(door.deriver, new).await?;
    let answers = db
        .run(store::recover(
            &session,
            &used,
            &hash_of(&next),
            &password,
            door.cipher,
        )?)
        .await?;
    if answers[0].is_empty() {
        return Err(AuthError::WrongRecoveryCode.into());
    }
    Ok((session, next))
}

/// One place where the user is signed in. Never has the key of its session: with it, anybody could
/// get in.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    id: String,
    name: String,
    is_app: bool,
    current: bool,
    since: i64,
    last_used: i64,
}

pub async fn devices<D: Database>(door: &Door<'_, D>, token: &str) -> Done<Vec<Device>> {
    let query = store::select_devices(token, door.now);
    let mut answers = door.db.run(vec![query]).await?;
    door.cipher
        .open_rows(&mut answers[0], &[(1, Field::SessionAgent)])?;
    // The one that asks is always there.
    if answers[0].is_empty() {
        return Err(Failure::SIGNED_OUT);
    }
    let devices = answers[0].iter().map(|row| {
        let (name, is_app) = describe(row.maybe_text(1)?.unwrap_or_default());
        Ok(Device {
            id: row.text(0)?.into(),
            name,
            is_app,
            current: row.integer(2)? == 1,
            since: row.integer(3)?,
            last_used: row.integer(4)?,
        })
    });
    devices.collect()
}

pub async fn close_device<D: Database>(door: &Door<'_, D>, token: &str, id: &str) -> Done<()> {
    let answers = door.db.run(store::close(token, id, door.now)).await?;
    let asking = answers[0].first().ok_or(Failure::SIGNED_OUT)?;
    if asking.integer(0)? == 1 {
        // It would leave this device without knowing it: signing out also cleans what it keeps.
        return Err(AuthError::OwnDevice.into());
    }
    if answers[1].is_empty() {
        return Err(AuthError::DeviceNotFound.into());
    }
    Ok(())
}

pub async fn close_other_devices<D: Database>(door: &Door<'_, D>, token: &str) -> Done<()> {
    let answers = door.db.run(store::close_others(token, door.now)).await?;
    if answers[0].is_empty() {
        return Err(Failure::SIGNED_OUT);
    }
    Ok(())
}

use serde::{Deserialize, Deserializer};
use serde_json::{Value as Json, json};
use utoipa::ToSchema;

use super::application;
use super::domain::{Changes, User, UserError, check_new_username};
use super::schemas;
use crate::Context;
use crate::infrastructure::database::Database;
use crate::infrastructure::security::cookie;
use crate::modules::Done;
use crate::modules::auth::presentation::{door, with_session};
use crate::shared::types::schema::Wrong;
use crate::shared::utils::time::iso;
use crate::shared::{Failure, Request, Response};

impl From<UserError> for Failure {
    fn from(error: UserError) -> Self {
        let (status, code) = match error {
            UserError::SignedOut => (401, "UNAUTHORIZED"),
            UserError::UsernameTooShort => (400, "USERNAME_TOO_SHORT"),
            UserError::UsernameTooLong => (400, "USERNAME_TOO_LONG"),
            UserError::InvalidUsername => (400, "INVALID_USERNAME"),
            UserError::UsernameTaken => (400, "USERNAME_IS_ALREADY_TAKEN"),
            UserError::InvalidUser => (400, "INVALID_USER"),
            UserError::InvalidMonthStart => (400, "VALIDATION_ERROR"),
            UserError::NoChanges => (400, "NO_CHANGES"),
            UserError::CommonPassword => (400, "COMMON_PASSWORD"),
            UserError::PasswordTooShort => (400, "PASSWORD_TOO_SHORT"),
            UserError::PasswordTooLong => (400, "PASSWORD_TOO_LONG"),
            UserError::WrongPassword => (400, "INVALID_PASSWORD"),
            UserError::NoPassword => (400, "CREDENTIAL_ACCOUNT_NOT_FOUND"),
        };
        Self::coded(status, code, error.to_string())
    }
}

pub fn write(user: &User) -> Json {
    json!({
            "id": user.id, "name": user.name, "username": user.username,
            "image": user.image, "monthStart": user.month_start,
            "createdAt": iso(user.created_at), "updatedAt": iso(user.updated_at),
    })
}

/// The one of the request, if this server signed it.
fn token<D>(request: &Request, context: &Context<D>) -> Done<String> {
    let token = cookie::read(request, &context.secret)?;
    Ok(token.ok_or(UserError::SignedOut)?)
}

/// Tells an empty image, which goes back to the initial, from one that was not sent.
fn sent<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct Update {
    /// Nombre
    #[schema(nullable = false, max_length = 60)]
    name: Option<String>,
    /// Usuario
    #[schema(nullable = false, min_length = 3, max_length = 30)]
    username: Option<String>,
    /// Dibujo, o vacío para la inicial
    #[schema(value_type = Option<String>, examples("symbol:fox"))]
    #[serde(default, deserialize_with = "sent")]
    image: Option<Option<String>>,
    /// Día en que empieza su mes
    #[schema(nullable = false, minimum = 1, maximum = 31)]
    month_start: Option<i64>,
}

#[utoipa::path(
    post,
    path = "/api/auth/update-user",
    tag = "Usuario",
    summary = "Cambiar los datos del usuario",
    request_body = Update,
    responses((status = 200, body = schemas::Updated), Wrong)
)]
pub async fn update<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    let token = token(request, context)?;
    let Update {
        name,
        username,
        image,
        month_start,
    } = request.json()?;
    if let Some(username) = &username {
        check_new_username(username)?;
    }
    let changes = Changes {
        name,
        username,
        image,
        month_start,
    };
    changes.check()?;
    application::update(&door(request, context), &token, &changes).await?;
    Ok(Response::ok(&json!({ "status": true })))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct NewPassword {
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    current_password: String,
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    new_password: String,
    /// Cierra las demás sesiones
    #[serde(default)]
    revoke_other_sessions: bool,
}

#[utoipa::path(
    post,
    path = "/api/auth/change-password",
    tag = "Usuario",
    summary = "Cambiar la contraseña",
    description = "El código de recuperación deja de servir: hay que crear otro.",
    request_body = NewPassword,
    responses((status = 200, body = schemas::PasswordChanged), Wrong)
)]
pub async fn change_password<D: Database>(
    request: &Request,
    context: &Context<D>,
) -> Done<Response> {
    let input: NewPassword = request.json()?;
    let (user, session) = application::change_password(
        &door(request, context),
        &token(request, context)?,
        &input.current_password,
        &input.new_password,
        input.revoke_other_sessions,
    )
    .await?;
    let token = session.as_ref().map(|session| &session.token);
    let answer = Response::ok(&json!({ "token": token, "user": write(&user) }));
    match &session {
        Some(session) => with_session(answer, request, context, session),
        None => Ok(answer),
    }
}

// What asks for the password again.
#[derive(Deserialize, ToSchema)]
struct OwnPassword {
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    password: String,
}

#[utoipa::path(
    post,
    path = "/api/auth/delete-user",
    tag = "Usuario",
    summary = "Borrar el usuario y todo lo suyo",
    description = "No se puede deshacer.",
    request_body = OwnPassword,
    responses((status = 200, body = schemas::Deleted), Wrong)
)]
pub async fn delete<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    let OwnPassword { password } = request.json()?;
    let token = token(request, context)?;
    application::delete(&door(request, context), &token, &password).await?;
    Ok(
        Response::ok(&json!({ "success": true, "message": "User deleted" }))
            .with("set-cookie", cookie::erase(request)),
    )
}

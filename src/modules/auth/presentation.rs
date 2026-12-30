use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::Door;
use super::application::{self, NewUser};
use super::domain::session::{LASTS, Session};
use super::domain::{AuthError, Client};
use super::schemas;
use crate::Context;
use crate::infrastructure::database::Database;
use crate::infrastructure::security::cookie;
use crate::modules::users::domain::{User, UserError};
use crate::modules::users::presentation as users;
use crate::modules::{Done, done, write};
use crate::shared::types::schema::{Completed, Missing, NotAllowed, Unusable, Wrong};
use crate::shared::utils::time::iso;
use crate::shared::{Failure, Request, Response};

impl From<AuthError> for Failure {
    fn from(error: AuthError) -> Self {
        let text = error.to_string();
        let (status, code) = match error {
            AuthError::WrongUsernameOrPassword => (401, "INVALID_USERNAME_OR_PASSWORD"),
            AuthError::ImpossibleUsername(error) => return Self::from(error).with_status(422),
            AuthError::UserLocked => (429, "TOO_MANY_ATTEMPTS"),
            AuthError::TooMany { wait } => return Self::TooMany { wait },
            AuthError::WrongRecoveryCode => (401, "INVALID_RECOVERY_CODE"),
            AuthError::ImpossibleRecoveryCode => (400, "VALIDATION_ERROR"),
            AuthError::OwnDevice => return Self::told(400, text),
            AuthError::DeviceNotFound => return Self::told(404, text),
        };
        Self::coded(status, code, text)
    }
}

pub fn door<'a, D>(request: &Request, context: &'a Context<D>) -> Door<'a, D> {
    Door {
        db: &context.db,
        deriver: &*context.deriver,
        cipher: &context.cipher,
        client: Client {
            address: request.address(),
            agent: request.header("user-agent").unwrap_or_default().into(),
            action: request.path.trim_start_matches("/api/auth").into(),
        },
        now: context.now,
    }
}

/// Leaves the session in the device that asks.
pub fn with_session<D>(
    answer: Response,
    request: &Request,
    context: &Context<D>,
    session: &Session,
) -> Done<Response> {
    let cookie = cookie::write(request, &context.secret, &session.token, LASTS / 1000)?;
    Ok(answer.with("set-cookie", cookie))
}

fn write_session(session: &Session) -> Value {
    json!({
        "id": session.id, "token": session.token, "userId": session.user_id,
        "expiresAt": iso(session.expires_at), "ipAddress": session.address, "userAgent": session.user_agent,
        "createdAt": iso(session.created_at), "updatedAt": iso(session.updated_at),
    })
}

fn signed_in<D>(
    request: &Request,
    context: &Context<D>,
    (session, user): &(Session, User),
) -> Done<Response> {
    let body = json!({ "redirect": false, "token": session.token, "user": users::write(user) });
    with_session(Response::ok(&body), request, context, session)
}

#[derive(Deserialize, ToSchema)]
struct WithUsername {
    /// Usuario
    username: String,
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    password: String,
}

#[utoipa::path(
    post,
    path = "/api/auth/sign-in/username",
    tag = "Usuario",
    summary = "Entrar con el usuario",
    description = "Deja la sesión en una cookie. Máximo 10 intentos cada 5 minutos desde una dirección y 20 por hora de un usuario.",
    security(()),
    request_body = WithUsername,
    responses((status = 200, body = schemas::SignedIn), Wrong, NotAllowed, Unusable)
)]
pub async fn sign_in_with_username<D: Database>(
    request: &Request,
    context: &Context<D>,
) -> Done<Response> {
    let WithUsername { username, password } = request.json()?;
    let door = door(request, context);
    let entered = application::sign_in_with_username(&door, &username, &password).await?;
    signed_in(request, context, &entered)
}

// The app that people already have sends an email that it makes up. It is not looked at.
#[derive(Deserialize, ToSchema)]
struct Registration {
    /// Nombre
    #[schema(max_length = 60)]
    name: String,
    /// Usuario
    #[schema(min_length = 3, max_length = 30)]
    username: String,
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    password: String,
}

#[utoipa::path(
    post,
    path = "/api/auth/sign-up/email",
    tag = "Usuario",
    summary = "Registrarse",
    description = "No pide correo: la dirección se llama así por la versión 2. Abre la sesión y crea las categorías de inicio. Máximo 10 por hora desde una dirección.",
    security(()),
    request_body = Registration,
    responses((status = 200, body = schemas::SignedUp), Wrong)
)]
pub async fn sign_up<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    let Registration {
        name,
        username,
        password,
    } = request.json()?;
    let input = NewUser {
        name,
        username,
        password,
    };
    let (session, user) = application::sign_up(&door(request, context), input).await?;
    let body = json!({ "token": session.token, "user": users::write(&user) });
    with_session(Response::ok(&body), request, context, &session)
}

#[utoipa::path(
    get,
    path = "/api/auth/ok",
    tag = "Usuario",
    summary = "Saber si el servidor responde",
    security(()),
    responses((status = 200, body = Completed))
)]
pub async fn is_up() -> Response {
    Response::ok(&json!({ "ok": true }))
}

#[utoipa::path(
    get,
    path = "/api/auth/get-session",
    tag = "Usuario",
    summary = "Quién está adentro",
    security(()),
    responses((status = 200, body = Option<schemas::Inside>))
)]
pub async fn session<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    let found = match cookie::read(request, &context.secret)? {
        Some(token) => application::session(&door(request, context), &token).await?,
        None => None,
    };
    let Some((session, user, is_renewed)) = found else {
        let answer = Response::ok(&Value::Null);
        // One that no longer works is not sent again.
        let had_one = request
            .header("cookie")
            .is_some_and(|all| all.contains("session_token="));
        return Ok(if had_one {
            answer.with("set-cookie", cookie::erase(request))
        } else {
            answer
        });
    };
    let body = json!({ "session": write_session(&session), "user": users::write(&user) });
    let answer = Response::ok(&body);
    if is_renewed {
        with_session(answer, request, context, &session)
    } else {
        Ok(answer)
    }
}

#[utoipa::path(
    post,
    path = "/api/auth/sign-out",
    tag = "Usuario",
    summary = "Cerrar la sesión",
    security(()),
    responses((status = 200, body = schemas::SignedOut))
)]
pub async fn sign_out<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    if let Some(token) = cookie::read(request, &context.secret)? {
        application::sign_out(&door(request, context), &token).await?;
    }
    Ok(Response::ok(&json!({ "success": true })).with("set-cookie", cookie::erase(request)))
}

#[derive(Deserialize, ToSchema)]
struct OwnPassword {
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    password: String,
}

#[utoipa::path(
    post,
    path = "/api/auth/recovery-code",
    tag = "Usuario",
    summary = "Crear un código de recuperación",
    request_body = OwnPassword,
    responses((status = 200, body = schemas::NewCode), Wrong)
)]
pub async fn new_recovery_code<D: Database>(
    request: &Request,
    context: &Context<D>,
) -> Done<Response> {
    let OwnPassword { password } = request.json()?;
    let token = cookie::read(request, &context.secret)?.ok_or(UserError::SignedOut)?;
    let door = door(request, context);
    let code = application::new_recovery_code(&door, &token, &password).await?;
    Ok(Response::ok(&json!({ "code": code })))
}

#[derive(Deserialize, ToSchema)]
struct Forgotten {
    /// Usuario
    user: String,
    /// Código de recuperación
    code: String,
    /// Contraseña
    #[schema(format = Password, min_length = 8, max_length = 128)]
    password: String,
}

#[utoipa::path(
    post,
    path = "/api/auth/sign-in/recovery",
    tag = "Usuario",
    summary = "Entrar con el código de recuperación",
    description = "Cambia la contraseña, cierra las demás sesiones y gasta el código.",
    security(()),
    request_body = Forgotten,
    responses((status = 200, body = schemas::NextCode), Wrong, NotAllowed)
)]
pub async fn recover<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    let Forgotten {
        user,
        code,
        password,
    } = request.json()?;
    let door = door(request, context);
    let (session, next) = application::recover(&door, &user, &code, &password).await?;
    let answer = Response::ok(&json!({ "code": next }));
    with_session(answer, request, context, &session)
}

/// The one of the request, as the routes that are not of Better Auth say it.
fn token<D>(request: &Request, context: &Context<D>) -> Done<String> {
    cookie::read(request, &context.secret)?.ok_or(Failure::SIGNED_OUT)
}

#[utoipa::path(
    get,
    path = "/api/devices",
    tag = "Dispositivos",
    summary = "Dónde está abierta la sesión",
    responses((status = 200, body = [schemas::Device]))
)]
pub async fn devices<D: Database>(request: &Request, context: &Context<D>) -> Done<Response> {
    let token = token(request, context)?;
    let devices = application::devices(&door(request, context), &token).await?;
    Ok(Response::ok(&write(&devices)?))
}

#[utoipa::path(
    delete,
    path = "/api/devices/{id}",
    tag = "Dispositivos",
    summary = "Cerrar una sesión",
    params(("id" = String, Path)),
    responses((status = 200, body = Completed), Wrong, Missing)
)]
pub async fn close_device<D: Database>(
    request: &Request,
    context: &Context<D>,
    id: &str,
) -> Done<Response> {
    let token = token(request, context)?;
    application::close_device(&door(request, context), &token, id).await?;
    Ok(Response::ok(&done()?))
}

/// All of them, except the one that asks.
#[utoipa::path(
    delete,
    path = "/api/devices",
    tag = "Dispositivos",
    summary = "Cerrar las demás sesiones",
    responses((status = 200, body = Completed))
)]
pub async fn close_other_devices<D: Database>(
    request: &Request,
    context: &Context<D>,
) -> Done<Response> {
    let token = token(request, context)?;
    application::close_other_devices(&door(request, context), &token).await?;
    Ok(Response::ok(&done()?))
}

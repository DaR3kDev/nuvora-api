//! What the server can do, written as OpenAPI, and the page that shows it with Scalar. It comes out
//! of the `#[utoipa::path]` of each route and of the `schemas.rs` of each module, and
//! `tests/integration/docs.rs` compares it with what the server really answers.

use std::sync::LazyLock;

use utoipa::openapi::header::HeaderBuilder;
use utoipa::openapi::path::{Operation, PathItem};
use utoipa::openapi::schema::{AdditionalProperties, SchemaType, Type};
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::openapi::{
    Components, ContentBuilder, ObjectBuilder, OpenApi as Description, Ref, RefOr,
    Response as Answer, ResponseBuilder, Schema,
};
use utoipa::{Modify, OpenApi};

use crate::modules::{
    accounts, auth, budgets, categories, debts, pockets, recurring_transactions, reports,
    salary_plan, streak, transactions, transfers, users,
};
use crate::shared::response::{NO_PAGE, Response};
use crate::shared::types::schema::Error;

/// Scalar and nothing else: it cannot send what is typed here anywhere but to this server.
const POLICY: &str = "default-src 'none'; script-src https://cdn.jsdelivr.net/npm/@scalar/; \
    style-src 'unsafe-inline'; img-src 'self' data: blob:; font-src data:; connect-src 'self'; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// It is the same for everybody.
const CACHE: &str = "public, max-age=300";

/// In the order that the page shows them.
#[derive(OpenApi)]
#[openapi(
    info(title = "API de Nuvora", description = include_str!("introduction.md")),
    security(("session" = [])),
    components(schemas(Error)),
    modifiers(&Common),
    paths(
        auth::presentation::sign_up,
        auth::presentation::sign_in_with_username,
        auth::presentation::recover,
        auth::presentation::session,
        auth::presentation::sign_out,
        users::presentation::update,
        users::presentation::change_password,
        auth::presentation::new_recovery_code,
        users::presentation::delete,
        auth::presentation::is_up,
        auth::presentation::devices,
        auth::presentation::close_other_devices,
        auth::presentation::close_device,
        accounts::presentation::list,
        accounts::presentation::create,
        accounts::presentation::get,
        accounts::presentation::update,
        accounts::presentation::remove,
        accounts::presentation::set_archived,
        accounts::presentation::card_status,
        categories::presentation::list,
        categories::presentation::create,
        categories::presentation::get,
        categories::presentation::update,
        categories::presentation::remove,
        transactions::presentation::list,
        transactions::presentation::create,
        transactions::presentation::get,
        transactions::presentation::update,
        transactions::presentation::remove,
        transactions::presentation::search,
        transactions::presentation::import,
        transactions::presentation::undo_import,
        transfers::presentation::list,
        transfers::presentation::create,
        transfers::presentation::get,
        transfers::presentation::update,
        transfers::presentation::remove,
        recurring_transactions::presentation::list,
        recurring_transactions::presentation::create,
        recurring_transactions::presentation::get,
        recurring_transactions::presentation::update,
        recurring_transactions::presentation::remove,
        recurring_transactions::presentation::run,
        pockets::presentation::list,
        pockets::presentation::create,
        pockets::presentation::get,
        pockets::presentation::update,
        pockets::presentation::remove,
        pockets::presentation::set_status,
        pockets::presentation::movements,
        pockets::presentation::move_money,
        debts::presentation::list,
        debts::presentation::create,
        debts::presentation::update,
        debts::presentation::remove,
        debts::presentation::add_payment,
        debts::presentation::update_payment,
        debts::presentation::remove_payment,
        budgets::presentation::list,
        budgets::presentation::save,
        budgets::presentation::remove,
        salary_plan::presentation::get,
        salary_plan::presentation::save,
        salary_plan::presentation::remove,
        reports::presentation::summary,
        reports::presentation::history,
        streak::presentation::get,
        streak::presentation::mark_quiet,
        reports::presentation::export
    )
)]
struct Nuvora;

/// What is the same in all the routes.
struct Common;

impl Modify for Common {
    fn modify(&self, description: &mut Description) {
        description.info.license = None;
        for (path, item) in &mut description.paths.paths {
            for (method, operation) in operations(item) {
                complete(operation, method, path);
            }
        }
        let components = description.components.get_or_insert_default();
        close(components);
        add_answers(components);
        let cookie = ApiKeyValue::with_description(
            "__Secure-better-auth.session_token",
            "La pone el servidor al entrar. Va firmada y ninguna página puede leerla.",
        );
        let session = SecurityScheme::ApiKey(ApiKey::Cookie(cookie));
        components.add_security_scheme("session", session);
    }
}

fn operations(item: &mut PathItem) -> impl Iterator<Item = (&'static str, &mut Operation)> {
    let all = [
        ("get", &mut item.get),
        ("post", &mut item.post),
        ("put", &mut item.put),
        ("delete", &mut item.delete),
    ];
    all.into_iter()
        .filter_map(|(method, operation)| Some((method, operation.as_mut()?)))
}

fn complete(operation: &mut Operation, method: &str, path: &str) {
    operation.operation_id = Some(name_of(method, path));
    let answers = &mut operation.responses.responses;
    if let Some(RefOr::T(answer)) = answers.get_mut("200") {
        answer.description = "Bien".into();
    }
    // The ones that need no session say it.
    if operation.security.is_some() {
        operation.security = Some(vec![]);
    } else {
        answers.insert("401".into(), Ref::from_response_name("401").into());
    }
    answers.insert("429".into(), Ref::from_response_name("429").into());
}

/// `get /api/accounts/{id}` is `getAccountsId`.
fn name_of(method: &str, path: &str) -> String {
    let words = path
        .trim_start_matches("/api")
        .split(|letter: char| !letter.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty());
    words.fold(method.into(), |name, word| {
        name + &word[..1].to_uppercase() + &word[1..]
    })
}

/// Nothing travels that is not written.
fn close(components: &mut Components) {
    for (name, schema) in &mut components.schemas {
        if let RefOr::T(Schema::Object(object)) = schema
            && name != "Error"
        {
            object.additional_properties = Some(Box::new(AdditionalProperties::FreeForm(false)));
        }
    }
}

fn add_answers(components: &mut Components) {
    let known = [
        ("400", "Algo de la petición está mal"),
        ("401", "No hay sesión, o los datos para entrar no son"),
        ("404", "No existe, o es de otra persona"),
        ("409", "Contradice lo que ya está guardado"),
        ("422", "Los datos no sirven para un usuario"),
        ("429", "Demasiadas peticiones o intentos"),
    ];
    for (status, meaning) in known {
        let mut answer = failure(meaning);
        if status == "429" {
            let seconds = ObjectBuilder::new().schema_type(SchemaType::new(Type::Integer));
            let header = HeaderBuilder::new()
                .schema(Some(seconds))
                .description(Some("Segundos para volver a intentar"));
            answer
                .headers
                .insert("retry-after".into(), header.build().into());
        }
        components.responses.insert(status.into(), answer.into());
    }
}

fn failure(meaning: &str) -> Answer {
    let content = ContentBuilder::new().schema(Some(Ref::from_schema_name("Error")));
    ResponseBuilder::new()
        .description(meaning)
        .content("application/json", content.build())
        .build()
}

/// It never changes while the server is on.
static DESCRIPTION: LazyLock<String> = LazyLock::new(|| {
    let description = Nuvora::openapi().to_json();
    description.expect("it is only text and numbers")
});

pub fn page() -> Response {
    let page = include_str!("page.html").into();
    Response::new(200, "text/html; charset=utf-8", POLICY, CACHE, page)
}

pub fn description() -> Response {
    Response::new(200, "application/json", NO_PAGE, CACHE, DESCRIPTION.clone())
}

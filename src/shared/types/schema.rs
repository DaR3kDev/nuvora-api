//! What the documentation says the same way in several modules. The shapes of each one are in its
//! `schemas.rs`: nobody creates them, they only describe the JSON that travels.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::mem::take;

use utoipa::openapi::schema::{Object, SchemaFormat, SchemaType, Type};
use utoipa::openapi::{ObjectBuilder, Ref, RefOr, Response, Schema};
use utoipa::{IntoParams, IntoResponses, PartialSchema, ToSchema};

/// With the same list that checks what arrives.
pub fn one_of<const N: usize>(known: &[&'static str; N], description: &str) -> Schema {
    ObjectBuilder::new()
        .schema_type(SchemaType::new(Type::String))
        .description(Some(description))
        .enum_values(Some(*known))
        .into()
}

fn id(description: &str) -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(SchemaType::new(Type::String))
        .description(Some(description))
}

fn object_of<T: ToSchema>() -> Object {
    match T::schema() {
        RefOr::T(Schema::Object(object)) => object,
        _ => unreachable!("{} has fields", T::name()),
    }
}

/// The same fields, after an id.
fn with_id(id: ObjectBuilder, mut object: Object) -> RefOr<Schema> {
    if !object.properties.contains_key("id") {
        let fields = take(&mut object.properties);
        object.properties.insert("id".into(), id.build().into());
        object.properties.extend(fields);
        object.required.insert(0, "id".into());
    }
    RefOr::T(object.into())
}

fn name_of<T: ToSchema>() -> String {
    T::name().trim_end_matches("Input").into()
}

/// What is sent to create one: what a person writes, with the id of the operation.
pub struct New<T>(PhantomData<T>);

impl<T: ToSchema> PartialSchema for New<T> {
    fn schema() -> RefOr<Schema> {
        let id = id(
            "Lo elige quien pide, con `crypto.randomUUID()`. Repetir la petición con el mismo no la duplica.",
        );
        let id = id.format(Some(SchemaFormat::Custom("uuid".into())));
        with_id(id, object_of::<T>())
    }
}

impl<T: ToSchema> ToSchema for New<T> {
    fn name() -> Cow<'static, str> {
        format!("New{}", name_of::<T>()).into()
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        T::schemas(schemas);
    }
}

/// One that is saved: what a person wrote, all of it there, and what the server adds in `More`.
pub struct Stored<T, More = Nothing>(PhantomData<(T, More)>);

/// Nothing is added.
#[derive(ToSchema)]
pub struct Nothing {}

impl<T: ToSchema, More: ToSchema> PartialSchema for Stored<T, More> {
    fn schema() -> RefOr<Schema> {
        let mut object = object_of::<T>();
        object.properties.extend(object_of::<More>().properties);
        object.required = object.properties.keys().cloned().collect();
        with_id(id("Identificador"), object)
    }
}

impl<T: ToSchema, More: ToSchema> ToSchema for Stored<T, More> {
    fn name() -> Cow<'static, str> {
        name_of::<T>().into()
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        T::schemas(schemas);
        More::schemas(schemas);
    }
}

#[derive(ToSchema)]
pub struct Saved {
    /// El del registro guardado
    pub id: String,
}

#[derive(ToSchema)]
#[schema(as = Done)]
pub struct Completed {
    pub ok: bool,
}

/// `error` ya está escrito para la persona. Las rutas de `/api/auth` dan `code` y `message`.
#[derive(ToSchema)]
pub struct Error {
    #[schema(nullable = false)]
    pub error: Option<String>,
    #[schema(nullable = false)]
    pub code: Option<String>,
    #[schema(nullable = false)]
    pub message: Option<String>,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OfMonth {
    /// Mes, como AAAA-MM
    #[param(pattern = r"^\d{4}-\d{2}$", example = "2026-01")]
    pub month: String,
}

/// The answers that are written once, in `documentation/openapi.rs`.
macro_rules! answers {
    ($($name:ident = $status:literal),*) => {
        $(
            pub struct $name;

            impl IntoResponses for $name {
                fn responses() -> BTreeMap<String, RefOr<Response>> {
                    let answer = Ref::from_response_name($status);
                    BTreeMap::from([($status.into(), answer.into())])
                }
            }
        )*
    };
}

answers!(
    Wrong = "400",
    NotAllowed = "401",
    Missing = "404",
    Clash = "409",
    Unusable = "422"
);

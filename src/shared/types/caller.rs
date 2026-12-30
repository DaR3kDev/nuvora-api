//! Who asks, and what they said.

use std::ops::Deref;

use serde_json::Value as Json;

use crate::Context;
use crate::infrastructure::database::Database;
use crate::infrastructure::database::transaction::{Records, Who};

use crate::infrastructure::security::cookie;
use crate::shared::types::month::Month;
use crate::shared::{Failure, Request};

pub struct Caller<'a, D> {
    pub records: Records<'a, D>,
    pub request: &'a Request,
}

impl<'a, D> Deref for Caller<'a, D> {
    type Target = Records<'a, D>;

    fn deref(&self) -> &Self::Target {
        &self.records
    }
}

/// What a route answers: a text for the person when it is not possible.
pub type Answer = Result<Json, Failure>;

impl<'a, D: Database> Caller<'a, D> {
    pub fn new(request: &'a Request, context: &'a Context<D>) -> Result<Self, Failure> {
        let token = cookie::read(request, &context.secret)?.ok_or(Failure::SIGNED_OUT)?;
        let who = Who {
            token,
            now: context.now,
        };
        Ok(Self {
            records: Records::new(who, &context.db, &context.cipher),
            request,
        })
    }

    /// The one in the address.
    pub fn month(&self) -> Result<Month, Failure> {
        self.request
            .asked("month")
            .and_then(|month| Month::read(&month))
            .ok_or(Failure::said(400, "Usa el formato AAAA-MM para el mes."))
    }
}

//! Typed request input, validated before a handler runs: `Validated<T>` for JSON bodies
//! and `ValidatedQuery<T>` for query strings, the counterparts of the reference's
//! `Valid<T>` and `Query<T>`.
//!
//! The rules run on `validator`, chosen over `garde` because its errors carry a code and
//! parameters (`length` with `min`/`max`, `required`, `must_match`, …), which map onto
//! the reference's `422` JSON — per-field messages in Laravel's wording — without parsing
//! message text; `garde` reports messages only. Input structs declare the same rules the
//! reference declares (`required`, `email`, `max_length`, `password` + `confirmed`,
//! `one_of`, `min_value`/`max_value`) with `validator` attributes, and normalize first
//! (trim, lowercase an email, uppercase a currency) in `Input::prepare`, where the
//! reference puts its transforms.

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;
use validator::{Validate, ValidationError, ValidationErrors};

use super::errors::HttpError;

/// A request input: deserialized, normalized by `prepare`, then validated.
pub trait Input: DeserializeOwned + Validate {
    /// Normalizes the input before validation, as the reference's transforms do:
    /// trimming strings (never passwords), lowercasing emails, uppercasing currencies.
    fn prepare(&mut self) {}

    /// Cross-field rules the derive cannot state over optional fields, such as
    /// `password` + `confirmed`: add a `ValidationError` per broken rule.
    fn check(&self, _errors: &mut ValidationErrors) {}
}

/// Runs `prepare`, the derived rules and the cross-field `check`, as one validation.
fn validate<T: Input>(input: &mut T) -> Result<(), HttpError> {
    input.prepare();
    let mut errors = input.validate().err().unwrap_or_default();
    input.check(&mut errors);
    if errors.errors().is_empty() {
        Ok(())
    } else {
        Err(validation_error(errors))
    }
}

/// A JSON body that passed validation.
pub struct Validated<T>(pub T);

impl<T: Input> FromRequest<crate::AppState> for Validated<T> {
    type Rejection = HttpError;

    async fn from_request(request: Request, state: &crate::AppState) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(request, state)
            .await
            .map_err(|rejection| HttpError::Message {
                status: rejection.status(),
                message: rejection.body_text(),
            })?;

        if bytes.is_empty() {
            // No body is an empty input: a version check passes, required fields fail.
            return validated(serde_json::Value::Object(Default::default()));
        }

        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| HttpError::invalid("body", "The body must be a valid JSON object."))?;
        if !value.is_object() {
            return Err(HttpError::invalid("body", "The body must be a valid JSON object."));
        }

        validated(value)
    }
}

/// A query string that passed validation.
pub struct ValidatedQuery<T>(pub T);

impl<T: Input> FromRequestParts<crate::AppState> for ValidatedQuery<T> {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &crate::AppState) -> Result<Self, Self::Rejection> {
        let query = parts.uri.query().unwrap_or_default();
        let deserializer = serde_urlencoded::Deserializer::new(form_urlencoded::parse(query.as_bytes()));
        let mut input: T = serde_path_to_error::deserialize(deserializer).map_err(type_error)?;
        validate(&mut input)?;
        Ok(Self(input))
    }
}

fn validated<T: Input>(value: serde_json::Value) -> Result<Validated<T>, HttpError> {
    let mut input: T = serde_path_to_error::deserialize(value).map_err(type_error)?;
    validate(&mut input)?;
    Ok(Validated(input))
}

/// A value of the wrong type (a string where a number belongs, say) is a `422` for that
/// field, as a broken rule is.
fn type_error(error: serde_path_to_error::Error<impl std::fmt::Display>) -> HttpError {
    let field = error.path().to_string();
    if field == "." || field.is_empty() {
        HttpError::invalid("body", "The body must be a valid JSON object.")
    } else {
        let field = field.split(['.', '[']).next().unwrap_or(&field).to_owned();
        HttpError::invalid(&field, format!("The {} field is invalid.", display(&field)))
    }
}

fn validation_error(errors: ValidationErrors) -> HttpError {
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (field, errors) in errors.field_errors() {
        let messages = errors.iter().map(|error| message(&field, error)).collect();
        fields.insert(field.into_owned(), messages);
    }
    HttpError::Validation(fields)
}

/// Laravel's message for the rule `validator` reported, with the field's display name.
fn message(field: &str, error: &ValidationError) -> String {
    let name = display(field);
    let param = |key: &str| error.params.get(key).and_then(serde_json::Value::as_f64);

    match error.code.as_ref() {
        "required" => format!("The {name} field is required."),
        "email" => format!("The {name} field must be a valid email address."),
        "length" => {
            let value = error
                .params
                .get("value")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            if value.is_empty() {
                // An empty string breaks `required` in the reference, not a length rule.
                format!("The {name} field is required.")
            } else if let Some(max) = param("max").filter(|max| value.chars().count() as f64 > *max) {
                format!("The {name} field must not be greater than {} characters.", max as u64)
            } else if let Some(min) = param("min") {
                format!("The {name} field must be at least {} characters.", min as u64)
            } else {
                format!("The {name} field is invalid.")
            }
        }
        "range" => {
            let value = param("value").unwrap_or_default();
            if let Some(min) = param("min").filter(|min| value < *min) {
                format!("The {name} field must be at least {}.", number(min))
            } else if let Some(max) = param("max") {
                format!("The {name} field must not be greater than {}.", number(max))
            } else {
                format!("The {name} field is invalid.")
            }
        }
        "must_match" => format!("The {name} field confirmation does not match."),
        "one_of" => format!("The selected {name} is invalid."),
        _ => error
            .message
            .as_deref()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("The {name} field is invalid.")),
    }
}

fn display(field: &str) -> String {
    field.replace('_', " ")
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The reference's `one_of([…])` rule, for a `validator` custom check:
/// `#[validate(custom(function = "…"))]` on the field, delegating here.
pub fn one_of(value: &str, allowed: &[&str]) -> Result<(), ValidationError> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(ValidationError::new("one_of"))
    }
}

/// Trims a string field in `prepare`, as the reference's input trimming does. A field
/// left blank stays present-but-empty, so `required` is the rule it breaks.
pub fn trim(value: &mut Option<String>) {
    if let Some(text) = value {
        *text = text.trim().to_owned();
    }
}

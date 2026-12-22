//! Typed request input, validated before a handler runs: `Validated<T>` for the
//! `/api`'s JSON bodies, `ValidatedForm<T>` for the web/Inertia forms, and
//! `ValidatedQuery<T>` for query strings, the counterparts of the reference's
//! `Valid<T>` and `Query<T>`.
//!
//! The rules run on `validator`, chosen over `garde` because its errors carry a code and
//! parameters (`length` with `min`/`max`, `required`, `must_match`, …), which map onto
//! the reference's `422` JSON — per-field messages in Laravel's wording — without parsing
//! message text; `garde` reports messages only. Input structs declare the same rules the
//! reference declares (`required`, `email`, `max_length`, `password` + `confirmed`,
//! `one_of`, `min_value`/`max_value`) with `validator` attributes, and normalize first
//! (trim, lowercase an email, uppercase a currency) in `Input::prepare`, where the
//! reference puts its transforms. A web form submits every value as a string — a
//! checked checkbox as `"on"`, a number as its digits, a blank optional field as
//! `""` — and the Inertia client sends those strings in its JSON, so
//! `ValidatedForm<T>` reads a field whose string does not fit its type the way
//! the reference's framework reads a form value (`validated` below) before it is
//! called invalid. The `/api` keeps the typed-JSON contract instead:
//! `Validated<T>` never coerces, and a value of the wrong JSON type is a `422`.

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

/// A JSON body that passed validation: the `/api`'s typed contract, with no
/// form coercion — a string where a number belongs is a `422`.
pub struct Validated<T>(pub T);

impl<T: Input> FromRequest<crate::AppState> for Validated<T> {
    type Rejection = HttpError;

    async fn from_request(request: Request, state: &crate::AppState) -> Result<Self, Self::Rejection> {
        Ok(Self(validated(body(request, state).await?, false)?))
    }
}

/// A web/Inertia form body that passed validation: the same rules as
/// `Validated<T>`, but a form's strings are first read as the types they name
/// (a checkbox's `"on"`, a number's digits, a blank optional field).
pub struct ValidatedForm<T>(pub T);

impl<T: Input> FromRequest<crate::AppState> for ValidatedForm<T> {
    type Rejection = HttpError;

    async fn from_request(request: Request, state: &crate::AppState) -> Result<Self, Self::Rejection> {
        Ok(Self(validated(body(request, state).await?, true)?))
    }
}

/// The request body as a JSON object; no body is an empty input (a version
/// check passes, required fields fail).
async fn body(request: Request, state: &crate::AppState) -> Result<serde_json::Value, HttpError> {
    let bytes = Bytes::from_request(request, state)
        .await
        .map_err(|rejection| HttpError::Message {
            status: rejection.status(),
            message: rejection.body_text(),
        })?;

    if bytes.is_empty() {
        return Ok(serde_json::Value::Object(Default::default()));
    }

    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| HttpError::invalid("body", "The body must be a valid JSON object."))?;
    if !value.is_object() {
        return Err(HttpError::invalid("body", "The body must be a valid JSON object."));
    }
    Ok(value)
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

/// Deserializes and validates `value`. With `form`, a form's strings are read
/// as the types they name: each retry reads one field whose string did not fit
/// (a checkbox's `"on"`, a number's digits, a blank optional field) as the value
/// a form means by it, until the input fits or a field cannot be read that way
/// and is invalid as it stands. A string field is never rewritten: its value
/// already fits, however numeric it looks. Without `form` (the `/api`), a value
/// of the wrong JSON type is invalid as it stands.
fn validated<T: Input>(mut value: serde_json::Value, form: bool) -> Result<T, HttpError> {
    let mut input: T = loop {
        match serde_path_to_error::deserialize::<_, T>(value.clone()) {
            Ok(input) => break input,
            Err(error) => {
                let field = error.path().to_string();
                let field = field.split(['.', '[']).next().unwrap_or_default();
                if !form || field.is_empty() || field == "." || !read_as_form_value(&mut value, field) {
                    return Err(type_error(error));
                }
            }
        }
    };
    validate(&mut input)?;
    Ok(input)
}

/// Reads `field`'s form string as the value it names, in place; `false` when it
/// names none (or is not a string, or was already read once), leaving the type
/// error to answer for it.
fn read_as_form_value(value: &mut serde_json::Value, field: &str) -> bool {
    let Some(slot) = value.get_mut(field) else {
        return false;
    };
    let read = match &*slot {
        serde_json::Value::String(text) => match text.as_str() {
            "" => Some(serde_json::Value::Null),
            "on" | "true" => Some(serde_json::Value::Bool(true)),
            "false" => Some(serde_json::Value::Bool(false)),
            _ => text
                .parse::<i64>()
                .ok()
                .map(|number| serde_json::Value::Number(number.into())),
        },
        // A checkbox given as `1` or `0`, the other spelling a form may use.
        serde_json::Value::Number(number) => match number.as_i64() {
            Some(1) => Some(serde_json::Value::Bool(true)),
            Some(0) => Some(serde_json::Value::Bool(false)),
            _ => None,
        },
        _ => None,
    };
    match read {
        Some(read) => {
            *slot = read;
            true
        }
        None => false,
    }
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
/// left blank becomes absent, as the reference's empty-string-to-null conversion
/// leaves it: an optional field is then `None`, and a required one breaks `required`.
pub fn trim(value: &mut Option<String>) {
    if let Some(text) = value {
        let text = text.trim().to_owned();
        *value = (!text.is_empty()).then_some(text);
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;
    use validator::Validate;

    use super::{Input, trim, validated};

    #[derive(Debug, Deserialize, Validate)]
    struct Form {
        #[validate(required, length(min = 1, max = 255))]
        name: Option<String>,
        #[validate(skip)]
        #[serde(default)]
        paid: bool,
        #[validate(required)]
        total: Option<i64>,
        #[validate(skip)]
        due_on: Option<jiff::civil::Date>,
        #[validate(skip)]
        notes: Option<String>,
    }

    impl Input for Form {
        fn prepare(&mut self) {
            trim(&mut self.name);
            trim(&mut self.notes);
        }
    }

    #[test]
    fn a_forms_strings_are_read_as_the_types_they_name() {
        // As the Inertia client sends a submitted form: every value a string,
        // the checked checkbox `"on"`, the blank optional fields `""`.
        let form = validated::<Form>(
            json!({
                "name": "  Example  ",
                "paid": "on",
                "total": "42",
                "due_on": "",
                "notes": "",
            }),
            true,
        )
        .unwrap();

        assert_eq!(form.name.as_deref(), Some("Example"));
        assert!(form.paid);
        assert_eq!(form.total, Some(42));
        assert_eq!(form.due_on, None);
        assert_eq!(form.notes, None);
    }

    #[test]
    fn typed_values_and_numeric_strings_stand_as_they_are() {
        let form = validated::<Form>(
            json!({
                "name": "123",
                "paid": true,
                "total": 42,
                "due_on": "2026-01-31",
                "notes": "Example text",
            }),
            true,
        )
        .unwrap();

        assert_eq!(form.name.as_deref(), Some("123"), "a string field keeps its digits");
        assert!(form.paid);
        assert_eq!(form.total, Some(42));
        assert_eq!(form.due_on, Some(jiff::civil::date(2026, 1, 31)));
        assert_eq!(form.notes.as_deref(), Some("Example text"));
    }

    #[test]
    fn a_value_no_form_reading_fits_is_invalid() {
        let error = validated::<Form>(
            json!({
                "name": "Example",
                "paid": "perhaps",
                "total": "42",
            }),
            true,
        )
        .expect_err("a checkbox is not `perhaps`");

        assert!(format!("{error:?}").contains("paid"), "{error:?}");
    }

    #[test]
    fn typed_json_is_never_coerced() {
        // The `/api` contract: a form's spellings are the wrong JSON type there.
        for body in [
            json!({ "name": "Example", "paid": true, "total": "42" }),
            json!({ "name": "Example", "paid": "on", "total": 42 }),
            json!({ "name": "Example", "paid": 1, "total": 42 }),
            json!({ "name": "Example", "paid": true, "total": 42, "due_on": "" }),
        ] {
            assert!(validated::<Form>(body.clone(), false).is_err(), "{body}");
        }

        let form = validated::<Form>(json!({ "name": "Example", "paid": true, "total": 42 }), false).unwrap();
        assert!(form.paid);
        assert_eq!(form.total, Some(42));
    }
}

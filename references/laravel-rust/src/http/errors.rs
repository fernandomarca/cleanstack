use application::ApplicationError;
use domain::shared::RuleKind;
use infrastructure::shared::LaravelFailure;
use laravel::validation::InvalidInput;

/// A use case error that is not about one input field. API clients receive it as
/// `{ "message": "...", "code": "..." }` (see the renderer in `src/app.rs`).
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct CoreError {
    pub code: &'static str,
    pub message: String,
}

/// Translates a use case's error into the response the framework renders for it.
pub trait OrHttp<T> {
    fn or_http(self) -> laravel::Result<T>;
}

impl<T> OrHttp<T> for Result<T, ApplicationError> {
    fn or_http(self) -> laravel::Result<T> {
        self.map_err(to_http)
    }
}

fn to_http(error: ApplicationError) -> laravel::Error {
    if let ApplicationError::Infrastructure(source) = error {
        return match source.downcast::<LaravelFailure>() {
            Ok(failure) => failure.0,
            Err(other) => laravel::Error::msg(other.to_string()),
        };
    }

    let status = match (&error, error.rule_kind()) {
        (_, Some(RuleKind::InvalidInput { field })) => return invalid(field, &error.to_string()),
        (ApplicationError::Forbidden, _) | (_, Some(RuleKind::Forbidden)) => 403,
        (ApplicationError::NotFound, _) => 404,
        _ => 409,
    };

    laravel::Error::new(
        status,
        CoreError {
            code: error.code(),
            message: error.to_string(),
        },
    )
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

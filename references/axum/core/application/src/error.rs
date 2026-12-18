use domain::shared::{DomainRule, RuleKind};

#[derive(Debug, thiserror::Error)]
pub enum ApplicationError {
    /// A business rule of the domain was broken.
    #[error("{0}")]
    Domain(Box<dyn DomainRule>),
    #[error("The email has already been taken.")]
    EmailTaken,
    #[error("The resource was not found.")]
    NotFound,
    #[error("You may not perform this action.")]
    Forbidden,
    /// Someone else changed the aggregate since it was read; reload and try again.
    #[error("The resource was changed by someone else. Reload it and try again.")]
    Conflict,
    /// A failure in an adapter, such as the database or the queue, kept opaque to the core...
    #[error(transparent)]
    Infrastructure(Box<dyn std::error::Error + Send + Sync>),
}

impl<E: DomainRule> From<E> for ApplicationError {
    fn from(error: E) -> Self {
        Self::Domain(Box::new(error))
    }
}

impl ApplicationError {
    pub fn infrastructure(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Infrastructure(Box::new(error))
    }

    /// A stable, machine-readable code for clients, such as `identity.cannot_remove_self`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Domain(rule) => rule.code(),
            Self::EmailTaken => "identity.email_taken",
            Self::NotFound => "not_found",
            Self::Forbidden => "forbidden",
            Self::Conflict => "conflict.stale_version",
            Self::Infrastructure(_) => "internal_error",
        }
    }

    /// The domain rule's kind, so edges can choose a status without matching every rule.
    pub fn rule_kind(&self) -> Option<RuleKind> {
        match self {
            Self::Domain(rule) => Some(rule.kind()),
            Self::EmailTaken => Some(RuleKind::InvalidInput { field: "email" }),
            _ => None,
        }
    }
}

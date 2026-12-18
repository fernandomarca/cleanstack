//! The domain: entities, value objects, domain events and business rules, one module per bounded
//! context. Contexts never import each other; they share only `shared`.

pub mod identity;
// cleanstack:skip:start
pub mod sales;
// cleanstack:skip:end
pub mod shared;

#[cfg(test)]
mod properties;

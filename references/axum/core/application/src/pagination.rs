use serde::Serialize;

/// One page of results, independent of how any framework renders pagination links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub per_page: u64,
    pub current_page: u64,
}

impl<T> Page<T> {
    pub const MAX_PER_PAGE: u64 = 100;

    /// Clamps a requested page to sane bounds: page 1 or later, 1 to 100 items.
    pub fn bounds(page: u64, per_page: u64) -> (u64, u64) {
        (page.max(1), per_page.clamp(1, Self::MAX_PER_PAGE))
    }
}

use application::Page;
use laravel::pagination::Paginator;

/// Turns a use case's page into the framework's paginator, which renders the links and metadata.
pub fn to_paginator<T>(page: Page<T>) -> Paginator<T> {
    Paginator::new(page.items, page.total, page.per_page, page.current_page)
}

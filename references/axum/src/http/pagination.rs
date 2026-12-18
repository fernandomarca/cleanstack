//! A use case's page rendered the way the reference's framework paginator renders it:
//! the items under `data`, the counts, and the page links — with the request's filters
//! kept in every link, as `appends` does there. Links are path-relative; the reference
//! renders absolute URLs from its configured application URL, which this edge does not
//! have yet.

use application::Page;
use serde::Serialize;
use utoipa::ToSchema;

/// One page of a listing, with its links.
#[derive(Serialize, ToSchema)]
pub struct PaginatedResponse<T: ToSchema> {
    pub data: Vec<T>,
    pub current_page: u64,
    pub per_page: u64,
    pub total: u64,
    pub last_page: u64,
    pub from: Option<u64>,
    pub to: Option<u64>,
    pub path: String,
    pub first_page_url: String,
    pub last_page_url: String,
    pub prev_page_url: Option<String>,
    pub next_page_url: Option<String>,
    pub links: Vec<PaginationLink>,
}

#[derive(Serialize, ToSchema)]
pub struct PaginationLink {
    pub url: Option<String>,
    /// May contain HTML entities, such as `&laquo; Previous`.
    pub label: String,
    pub page: Option<u64>,
    pub active: bool,
}

impl<T: ToSchema> PaginatedResponse<T> {
    /// Renders `page` for the listing at `path`, keeping `filters` (the search term,
    /// say) in every link.
    pub fn new(page: Page<T>, path: &str, filters: &[(&str, &str)]) -> Self {
        let last_page = page.total.div_ceil(page.per_page.max(1)).max(1);
        // The requested page stands even past the end, with no items on it.
        let current = page.current_page.max(1);
        let count = page.items.len() as u64;
        let (from, to) = if count == 0 {
            (None, None)
        } else {
            let from = (current - 1) * page.per_page + 1;
            (Some(from), Some(from + count - 1))
        };
        let url = |target: u64| page_url(path, filters, target);

        let mut links = vec![PaginationLink {
            url: (current > 1).then(|| url(current - 1)),
            label: "&laquo; Previous".to_owned(),
            page: (current > 1).then(|| current - 1),
            active: false,
        }];
        for target in window(current, last_page) {
            links.push(match target {
                Some(target) => PaginationLink {
                    url: Some(url(target)),
                    label: target.to_string(),
                    page: Some(target),
                    active: target == current,
                },
                None => PaginationLink {
                    url: None,
                    label: "...".to_owned(),
                    page: None,
                    active: false,
                },
            });
        }
        links.push(PaginationLink {
            url: (current < last_page).then(|| url(current + 1)),
            label: "Next &raquo;".to_owned(),
            page: (current < last_page).then(|| current + 1),
            active: false,
        });

        Self {
            data: page.items,
            current_page: current,
            per_page: page.per_page,
            total: page.total,
            last_page,
            from,
            to,
            path: path.to_owned(),
            first_page_url: url(1),
            last_page_url: url(last_page),
            prev_page_url: (current > 1).then(|| url(current - 1)),
            next_page_url: (current < last_page).then(|| url(current + 1)),
            links,
        }
    }
}

/// The page numbers to link, with `None` for a gap, in the reference paginator's shape:
/// every page when there are few, a window around the current one when there are many.
fn window(current: u64, last: u64) -> Vec<Option<u64>> {
    const SIDE: u64 = 3;
    if last <= SIDE * 2 + 5 {
        return (1..=last).map(Some).collect();
    }
    if current <= SIDE + 3 {
        let mut pages: Vec<_> = (1..=SIDE + 5).map(Some).collect();
        pages.extend([None, Some(last - 1), Some(last)]);
        return pages;
    }
    if current > last - (SIDE + 3) {
        let mut pages = vec![Some(1), Some(2), None];
        pages.extend((last - (SIDE + 4)..=last).map(Some));
        return pages;
    }
    let mut pages = vec![Some(1), Some(2), None];
    pages.extend((current - SIDE..=current + SIDE).map(Some));
    pages.extend([None, Some(last - 1), Some(last)]);
    pages
}

fn page_url(path: &str, filters: &[(&str, &str)], page: u64) -> String {
    let mut url = format!("{path}?page={page}");
    for (key, value) in filters {
        url.push_str(&format!("&{key}={}", encode(value)));
    }
    url
}

/// Percent-encodes a query value, leaving the unreserved characters alone.
fn encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The requested page from a `page` query value: anything unreadable is page 1, as the
/// reference's paginator treats it.
pub fn current_page(value: Option<&str>) -> u64 {
    value.and_then(|value| value.parse().ok()).unwrap_or(1)
}

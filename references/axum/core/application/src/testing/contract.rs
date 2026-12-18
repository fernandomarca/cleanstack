//! Behaviour every adapter must share with the fakes, so tests against fakes stay truthful.
//! Each check expects an empty store.

use domain::identity::{Email, PasswordHash, Role, User, UserId, UserName};
// cleanstack:skip:start
use domain::sales::{Currency, CustomerId, Money, Order, OrderId, Quantity, Sku};
use jiff::Timestamp;
// cleanstack:skip:end
use uuid::Uuid;

use crate::ApplicationError;
use crate::identity::ListUsersQuery;
use crate::identity::ports::{UserQueries, UserRepository};
// cleanstack:skip:start
use crate::sales::ports::{OrderQueries, OrderRepository};
// cleanstack:skip:end

fn new_user(id: u128, name: &str, email: &str) -> User {
    User::register(
        UserId::new(Uuid::from_u128(id)),
        UserName::parse(name).unwrap(),
        Email::parse(email).unwrap(),
        PasswordHash::new("contract-hash".into()),
        Role::Admin,
        UserId::new(Uuid::from_u128(0xFF)),
    )
}

pub async fn user_repository_contract(users: &impl UserRepository) {
    let email = Email::parse("contract@example.com").unwrap();
    assert!(
        !users.email_exists(&email).await.unwrap(),
        "an empty store has no emails"
    );

    let user = new_user(0xC1, "Contract User", "contract@example.com");
    users.add(&user).await.unwrap();

    assert!(users.email_exists(&email).await.unwrap(), "an added email exists");
    let found = users
        .find(user.id())
        .await
        .unwrap()
        .expect("an added user can be found by its own id");
    assert_eq!(found.name().as_str(), "Contract User");
    assert_eq!(found.email().as_str(), "contract@example.com");
    assert_eq!(
        found.password().as_str(),
        "contract-hash",
        "the hash is stored as given"
    );
    assert_eq!(found.role(), Role::Admin, "the role is stored");

    assert_eq!(found.version(), 1, "a new user is stored at version 1");

    let mut changed = users.find(user.id()).await.unwrap().unwrap();
    changed
        .update(
            UserName::parse("Changed Name").unwrap(),
            Email::parse("changed@example.com").unwrap(),
            Role::Member,
            UserId::new(Uuid::from_u128(0xFF)),
        )
        .unwrap();
    assert_eq!(users.save(&changed).await.unwrap(), 2, "saving bumps the version");
    let reloaded = users.find(user.id()).await.unwrap().unwrap();
    assert_eq!(
        (
            reloaded.name().as_str(),
            reloaded.email().as_str(),
            reloaded.role(),
            reloaded.version()
        ),
        ("Changed Name", "changed@example.com", Role::Member, 2),
        "the change is stored"
    );
    assert!(
        matches!(users.save(&found).await, Err(ApplicationError::Conflict)),
        "a save based on version 1 loses to version 2"
    );
    assert_eq!(
        users.find(user.id()).await.unwrap().unwrap().name().as_str(),
        "Changed Name"
    );

    users.remove(&reloaded).await.unwrap();
    assert!(users.find(user.id()).await.unwrap().is_none(), "a removed user is gone");
    assert!(
        matches!(users.save(&reloaded).await, Err(ApplicationError::NotFound)),
        "saving a removed user finds nothing"
    );
    assert!(
        !users
            .email_exists(&Email::parse("changed@example.com").unwrap())
            .await
            .unwrap(),
        "a removed email is free again"
    );
}

pub async fn user_queries_contract(users: &impl UserRepository, queries: &impl UserQueries) {
    for (id, name, email) in [
        (0xD1, "Jane Doe", "jane@example.com"),
        (0xD2, "John Smith", "john@example.org"),
        (0xD3, "Alice Brown", "alice@example.com"),
    ] {
        users.add(&new_user(id, name, email)).await.unwrap();
    }

    let search = |term: Option<&str>, page, per_page| ListUsersQuery {
        search: term.map(str::to_owned),
        page,
        per_page,
    };

    let by_name = queries.search(&search(Some("DOE"), 1, 10)).await.unwrap();
    assert_eq!(by_name.total, 1, "search ignores case");
    assert_eq!(by_name.items[0].name, "Jane Doe");
    assert_eq!(by_name.items[0].role, "admin");

    let by_email = queries.search(&search(Some("example.org"), 1, 10)).await.unwrap();
    assert_eq!(by_email.items[0].name, "John Smith", "search matches emails");

    let second = queries.search(&search(None, 2, 2)).await.unwrap();
    assert_eq!(second.total, 3);
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.items[0].name, "John Smith", "results are ordered by name");
}

// cleanstack:skip:start
fn draft(id: u128, customer: u128) -> Order {
    let mut order = Order::draft(
        OrderId::new(Uuid::from_u128(id)),
        CustomerId::new(Uuid::from_u128(customer)),
        Currency::Brl,
    );
    order.pull_events();
    order
}

fn line(order: &mut Order, sku: &str, quantity: u32, minor: i64) {
    order
        .add_line(
            Sku::parse(sku).unwrap(),
            Quantity::new(quantity).unwrap(),
            Money::new(minor, Currency::Brl).unwrap(),
        )
        .unwrap();
}

pub async fn order_repository_contract(orders: &impl OrderRepository) {
    let mut order = draft(0xE1, 0xC1);
    assert_eq!(
        orders.add(&order).await.unwrap(),
        1,
        "a new order is stored at version 1"
    );

    let mut stored = orders
        .find(order.id())
        .await
        .unwrap()
        .expect("an added order can be found");
    assert_eq!(stored.version(), 1);
    line(&mut stored, "AB-1", 2, 1000);
    line(&mut stored, "CD-2", 1, 250);
    stored.place(Timestamp::from_second(1_800_000_000).unwrap()).unwrap();
    assert_eq!(orders.save(&stored).await.unwrap(), 2, "saving bumps the version");

    let reloaded = orders.find(order.id()).await.unwrap().unwrap();
    assert_eq!(reloaded.version(), 2);
    assert_eq!(reloaded.status(), stored.status());
    assert_eq!(
        reloaded.lines(),
        stored.lines(),
        "lines keep their order, SKUs, quantities and prices"
    );
    assert_eq!(reloaded.total().unwrap().minor(), 2250);
    assert_eq!(reloaded.placed_at(), stored.placed_at());

    line(&mut order, "EF-3", 1, 1);
    let stale = orders.save(&order).await;
    assert!(
        matches!(stale, Err(ApplicationError::Conflict)),
        "a save based on version 1 loses to version 2"
    );
    assert_eq!(
        orders.find(order.id()).await.unwrap().unwrap().lines().len(),
        2,
        "the stale save changed nothing"
    );

    assert!(
        orders
            .find(OrderId::new(Uuid::from_u128(0xEE)))
            .await
            .unwrap()
            .is_none()
    );

    let customer = CustomerId::new(Uuid::from_u128(0xC1));
    let other_draft = draft(0xE2, 0xC2);
    let own_draft = draft(0xE3, 0xC1);
    orders.add(&other_draft).await.unwrap();
    orders.add(&own_draft).await.unwrap();

    let drafts = orders.drafts_of(customer).await.unwrap();
    assert_eq!(
        drafts.iter().map(Order::id).collect::<Vec<_>>(),
        vec![own_draft.id()],
        "only the customer's orders still in draft, not their placed one nor someone else's"
    );
    assert_eq!(drafts[0].version(), 1, "drafts load with their stored version");
}

pub async fn order_queries_contract(orders: &impl OrderRepository, queries: &impl OrderQueries) {
    let customer = CustomerId::new(Uuid::from_u128(0xC1));

    for (id, owner) in [(0xF1, 0xC1), (0xF2, 0xC2), (0xF3, 0xC1)] {
        let mut order = draft(id, owner);
        line(&mut order, "AB-1", 3, 100);
        orders.add(&order).await.unwrap();
    }

    let mine = queries.list(Some(customer), 1, 10).await.unwrap();
    assert_eq!(mine.total, 2, "a customer only sees their own orders");
    assert!(mine.items.iter().all(|order| order.customer_id == customer.value()));
    assert_eq!(mine.items[0].total_minor, 300);
    assert_eq!(mine.items[0].line_count, 1);
    assert_eq!(mine.items[0].status, "draft");

    let everyone = queries.list(None, 1, 2).await.unwrap();
    assert_eq!(
        (everyone.total, everyone.items.len()),
        (3, 2),
        "without a customer every order is listed and paged"
    );
}
// cleanstack:skip:end

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::InMemoryUsers;
    // cleanstack:skip:start
    use crate::testing::InMemoryOrders;
    // cleanstack:skip:end

    #[tokio::test]
    async fn the_in_memory_users_honour_the_contracts() {
        user_repository_contract(&InMemoryUsers::default()).await;

        let users = InMemoryUsers::default();
        user_queries_contract(&users, &users).await;
    }

    // cleanstack:skip:start
    #[tokio::test]
    async fn the_in_memory_orders_honour_the_contracts() {
        order_repository_contract(&InMemoryOrders::default()).await;

        let orders = InMemoryOrders::default();
        order_queries_contract(&orders, &orders).await;
    }
    // cleanstack:skip:end
}

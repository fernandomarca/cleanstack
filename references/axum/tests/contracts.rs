//! The SeaORM adapters must behave like the in-memory fakes the core's tests rely on, so the
//! shared port contracts run against them here. Gated on `TEST_DATABASE_URL` (see
//! `tests/support`): without a PostgreSQL to scratch on, each test says it is skipping.

mod support;

use application::ApplicationError;
use application::identity::ports::UserRepository;
use application::ports::UnitOfWork;
use application::testing::contract::{user_queries_contract, user_repository_contract};
// cleanstack:skip:start
use application::sales::ports::PriceList;
use application::testing::contract::{order_queries_contract, order_repository_contract};
use domain::sales::{Currency, Money, Sku};
use infrastructure::sales::{SeaOrmOrderQueries, SeaOrmOrderRepository, SeaOrmPriceList};
// cleanstack:skip:end
use domain::identity::{Email, PasswordHash, Role, User, UserId, UserName};
use infrastructure::identity::{SeaOrmUserQueries, SeaOrmUserRepository};
use infrastructure::shared::SeaOrmUnitOfWork;
use uuid::Uuid;

fn user(id: u128, email: &str) -> User {
    User::register(
        UserId::new(Uuid::from_u128(id)),
        UserName::parse("Rollback").unwrap(),
        Email::parse(email).unwrap(),
        PasswordHash::new("hash".into()),
        Role::Member,
        UserId::new(Uuid::from_u128(1)),
    )
}

#[tokio::test]
async fn the_sea_orm_user_repository_honours_the_contract() {
    let test = crate::test_db_or_skip!();
    user_repository_contract(&SeaOrmUserRepository::new(test.db.clone())).await;
    test.cleanup().await;
}

#[tokio::test]
async fn the_sea_orm_user_queries_honour_the_contract() {
    let test = crate::test_db_or_skip!();
    user_queries_contract(
        &SeaOrmUserRepository::new(test.db.clone()),
        &SeaOrmUserQueries::new(test.db.clone()),
    )
    .await;
    test.cleanup().await;
}

// cleanstack:skip:start
#[tokio::test]
async fn the_sea_orm_order_repository_honours_the_contract() {
    let test = crate::test_db_or_skip!();
    order_repository_contract(&SeaOrmOrderRepository::new(test.db.clone())).await;
    test.cleanup().await;
}

#[tokio::test]
async fn the_sea_orm_order_queries_honour_the_contract() {
    let test = crate::test_db_or_skip!();
    order_queries_contract(
        &SeaOrmOrderRepository::new(test.db.clone()),
        &SeaOrmOrderQueries::new(test.db.clone()),
    )
    .await;
    test.cleanup().await;
}

#[tokio::test]
async fn the_sea_orm_price_list_prices_a_sku_per_currency() {
    let test = crate::test_db_or_skip!();
    test.db
        .execute_unprepared(
            "INSERT INTO prices (id, sku, currency, unit_price_minor, created_at, updated_at) \
             VALUES ('00000000-0000-7000-8000-000000000001', 'AB-1', 'BRL', 1250, now(), now())",
        )
        .await
        .unwrap();
    let sku = Sku::parse("ab-1").unwrap();
    let prices = SeaOrmPriceList::new(test.db.clone());

    assert_eq!(
        prices.price_of(&sku, Currency::Brl).await.unwrap(),
        Some(Money::new(1250, Currency::Brl).unwrap())
    );
    assert_eq!(
        prices.price_of(&sku, Currency::Usd).await.unwrap(),
        None,
        "a price in one currency says nothing about another"
    );
    test.cleanup().await;
}
// cleanstack:skip:end

#[tokio::test]
async fn a_failed_unit_of_work_rolls_back_its_writes() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    let result: Result<(), _> = unit_of_work
        .run(Box::pin(async {
            users.add(&user(0x10, "rollback@example.test")).await?;
            Err(ApplicationError::EmailTaken)
        }))
        .await;

    assert!(
        matches!(result, Err(ApplicationError::EmailTaken)),
        "the work's own error is returned"
    );
    assert!(
        users.find(UserId::new(Uuid::from_u128(0x10))).await.unwrap().is_none(),
        "the write rolled back with it"
    );
    test.cleanup().await;
}

#[tokio::test]
async fn a_successful_unit_of_work_commits_its_writes() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    unit_of_work
        .run(Box::pin(async {
            users.add(&user(0x11, "commit@example.test")).await?;
            Ok(())
        }))
        .await
        .unwrap();

    assert!(users.find(UserId::new(Uuid::from_u128(0x11))).await.unwrap().is_some());
    test.cleanup().await;
}

#[tokio::test]
async fn a_failed_inner_unit_of_work_rolls_back_only_its_savepoint() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    unit_of_work
        .run(Box::pin(async {
            users.add(&user(0x20, "outer@example.test")).await?;

            let inner: Result<(), _> = unit_of_work
                .run(Box::pin(async {
                    users.add(&user(0x21, "inner@example.test")).await?;
                    Err(ApplicationError::EmailTaken)
                }))
                .await;
            assert!(matches!(inner, Err(ApplicationError::EmailTaken)));

            // The outer transaction is still usable after the savepoint rolled back.
            users.add(&user(0x22, "after@example.test")).await?;
            Ok(())
        }))
        .await
        .unwrap();

    for (id, present) in [(0x20, true), (0x21, false), (0x22, true)] {
        assert_eq!(
            users.find(UserId::new(Uuid::from_u128(id))).await.unwrap().is_some(),
            present,
            "user {id:#x}"
        );
    }
    test.cleanup().await;
}

#[tokio::test]
async fn a_committed_inner_unit_of_work_still_rolls_back_with_the_outer() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    let result: Result<(), _> = unit_of_work
        .run(Box::pin(async {
            unit_of_work
                .run(Box::pin(async {
                    users.add(&user(0x23, "inner@example.test")).await?;
                    Ok(())
                }))
                .await?;
            Err(ApplicationError::EmailTaken)
        }))
        .await;

    assert!(matches!(result, Err(ApplicationError::EmailTaken)));
    assert!(
        users.find(UserId::new(Uuid::from_u128(0x23))).await.unwrap().is_none(),
        "releasing a savepoint is not a commit"
    );
    test.cleanup().await;
}

#[tokio::test]
async fn cancelling_a_unit_of_work_rolls_back_and_frees_the_pool() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    // Cancel while the work is parked after its write.
    let parked_users = users.clone();
    let parked = tokio::spawn(async move {
        unit_of_work
            .run(Box::pin(async move {
                parked_users.add(&user(0x30, "cancelled@example.test")).await?;
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                Ok(())
            }))
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    parked.abort();
    assert!(parked.await.unwrap_err().is_cancelled());

    assert!(
        users.find(UserId::new(Uuid::from_u128(0x30))).await.unwrap().is_none(),
        "the cancelled write never committed"
    );

    // Cancel while a statement is in flight on the ambient connection.
    let db = test.db.clone();
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());
    let in_flight = tokio::spawn(async move {
        unit_of_work
            .run(Box::pin(async move {
                db.execute_unprepared("SELECT pg_sleep(60)")
                    .await
                    .map_err(ApplicationError::infrastructure)?;
                Ok(())
            }))
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    in_flight.abort();
    assert!(in_flight.await.unwrap_err().is_cancelled());

    // The pool answers again, promptly: no transaction is left hanging on a connection.
    tokio::time::timeout(std::time::Duration::from_secs(10), test.db.ping())
        .await
        .expect("the pool is not stuck")
        .unwrap();
    users.add(&user(0x31, "afterwards@example.test")).await.unwrap();

    test.cleanup().await;
}

#[tokio::test]
async fn migrations_roll_back_and_apply_again() {
    let test = crate::test_db_or_skip!();

    migration::rollback(&test.db, 1).await.unwrap();
    migration::migrate(&test.db).await.unwrap();

    let users = SeaOrmUserRepository::new(test.db.clone());
    users.add(&user(0x60, "again@example.test")).await.unwrap();
    assert!(
        users.find(UserId::new(Uuid::from_u128(0x60))).await.unwrap().is_some(),
        "the schema is whole again after rolling back and reapplying"
    );
    test.cleanup().await;
}

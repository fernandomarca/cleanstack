use domain::sales::{Currency, CustomerId, OrderEvent, OrderId};
use uuid::Uuid;

use super::*;
use crate::testing::{
    FixedClock, InMemoryOrders, InMemoryPrices, InlineTransaction, RecordedEvents, SequentialIds, admin, member,
};

type Events = RecordedEvents<OrderEvent>;

struct Sales {
    orders: InMemoryOrders,
    prices: InMemoryPrices,
    ids: SequentialIds,
    events: Events,
}

impl Sales {
    fn new() -> Self {
        Self {
            orders: InMemoryOrders::default(),
            prices: InMemoryPrices::with(&[("AB-1", Currency::Brl, 1250), ("CD-2", Currency::Brl, 990)]),
            ids: SequentialIds::default(),
            events: Events::default(),
        }
    }

    async fn create(&self, actor: &Actor) -> OrderOutput {
        CreateOrder::new(
            self.orders.clone(),
            self.ids.clone(),
            self.events.clone(),
            InlineTransaction::default(),
        )
        .execute(actor, CreateOrderCommand { currency: "brl".into() })
        .await
        .unwrap()
    }

    async fn add_line(
        &self,
        actor: &Actor,
        order: Uuid,
        sku: &str,
        expected_version: Option<u64>,
    ) -> Result<OrderOutput, ApplicationError> {
        AddOrderLine::new(
            self.orders.clone(),
            self.prices.clone(),
            self.events.clone(),
            InlineTransaction::default(),
        )
        .execute(
            actor,
            AddOrderLineCommand {
                order_id: order,
                sku: sku.into(),
                quantity: 2,
                expected_version,
            },
        )
        .await
    }

    async fn place(&self, actor: &Actor, order: Uuid) -> Result<OrderOutput, ApplicationError> {
        PlaceOrder::new(
            self.orders.clone(),
            FixedClock::default(),
            self.events.clone(),
            InlineTransaction::default(),
        )
        .execute(
            actor,
            PlaceOrderCommand {
                order_id: order,
                expected_version: None,
            },
        )
        .await
    }

    async fn cancel_drafts_of(
        &self,
        actor: &Actor,
        customer: Uuid,
    ) -> Result<CancelCustomerDraftsOutput, ApplicationError> {
        CancelCustomerDrafts::new(
            self.orders.clone(),
            FixedClock::default(),
            self.events.clone(),
            InlineTransaction::default(),
        )
        .execute(actor, CancelCustomerDraftsCommand { customer_id: customer })
        .await
    }

    async fn cancel(&self, actor: &Actor, order: Uuid) -> Result<OrderOutput, ApplicationError> {
        CancelOrder::new(
            self.orders.clone(),
            FixedClock::default(),
            self.events.clone(),
            InlineTransaction::default(),
        )
        .execute(
            actor,
            CancelOrderCommand {
                order_id: order,
                expected_version: None,
            },
        )
        .await
    }
}

#[tokio::test]
async fn a_customer_drafts_fills_and_places_an_order() {
    let sales = Sales::new();

    let draft = sales.create(&member()).await;
    assert_eq!(
        (draft.status.as_str(), draft.currency.as_str(), draft.version),
        ("draft", "BRL", 1)
    );

    let filled = sales.add_line(&member(), draft.id, "ab-1", Some(1)).await.unwrap();
    assert_eq!((filled.total_minor, filled.version), (2500, 2));
    assert_eq!(filled.lines[0].sku, "AB-1");

    let placed = sales.place(&member(), draft.id).await.unwrap();
    assert_eq!((placed.status.as_str(), placed.version), ("placed", 3));
    assert_eq!(placed.placed_at, Some(FixedClock::default().0));

    let id = OrderId::new(draft.id);
    let customer = CustomerId::new(member().id);
    assert_eq!(
        sales.events.all(),
        [
            OrderEvent::Drafted { order_id: id, customer },
            OrderEvent::Placed {
                order_id: id,
                customer,
                total: domain::sales::Money::new(2500, domain::sales::Currency::Brl).unwrap()
            },
        ]
    );
}

#[tokio::test]
async fn a_stale_version_is_refused_with_a_conflict() {
    let sales = Sales::new();
    let draft = sales.create(&member()).await;
    sales.add_line(&member(), draft.id, "AB-1", Some(1)).await.unwrap();

    let result = sales.add_line(&member(), draft.id, "CD-2", Some(1)).await;

    assert!(matches!(result, Err(ApplicationError::Conflict)));
    assert_eq!(result.unwrap_err().code(), "conflict.stale_version");
}

#[tokio::test]
async fn other_customers_orders_look_missing() {
    let sales = Sales::new();
    let draft = sales.create(&member()).await;
    let stranger = Actor {
        id: Uuid::from_u128(0xBAD),
        is_admin: false,
    };

    assert!(matches!(
        sales.add_line(&stranger, draft.id, "AB-1", None).await,
        Err(ApplicationError::NotFound)
    ));
    assert!(matches!(
        sales.cancel(&stranger, draft.id).await,
        Err(ApplicationError::NotFound)
    ));
    assert!(matches!(
        GetOrder::new(sales.orders.clone())
            .execute(&stranger, GetOrderQuery { order_id: draft.id })
            .await,
        Err(ApplicationError::NotFound)
    ));
}

#[tokio::test]
async fn admins_may_cancel_and_see_any_order_but_not_fill_it() {
    let sales = Sales::new();
    let draft = sales.create(&member()).await;

    assert!(
        GetOrder::new(sales.orders.clone())
            .execute(&admin(), GetOrderQuery { order_id: draft.id })
            .await
            .is_ok()
    );
    assert!(matches!(
        sales.add_line(&admin(), draft.id, "AB-1", None).await,
        Err(ApplicationError::NotFound)
    ));
    assert_eq!(sales.cancel(&admin(), draft.id).await.unwrap().status, "cancelled");
}

#[tokio::test]
async fn domain_rules_surface_with_their_codes() {
    let sales = Sales::new();
    let draft = sales.create(&member()).await;

    assert_eq!(
        sales.place(&member(), draft.id).await.unwrap_err().code(),
        "sales.order_empty"
    );
    assert_eq!(
        sales
            .add_line(&member(), draft.id, "not valid", None)
            .await
            .unwrap_err()
            .code(),
        "sales.invalid_sku"
    );

    sales.cancel(&member(), draft.id).await.unwrap();
    assert_eq!(
        sales.cancel(&member(), draft.id).await.unwrap_err().code(),
        "sales.order_already_cancelled"
    );
}

#[tokio::test]
async fn customers_list_their_own_orders_and_admins_list_all() {
    let sales = Sales::new();
    sales.create(&member()).await;
    sales
        .create(&Actor {
            id: Uuid::from_u128(0xC2),
            is_admin: false,
        })
        .await;

    let list = |actor: Actor| {
        let orders = sales.orders.clone();
        async move {
            ListOrders::new(orders)
                .execute(&actor, ListOrdersQuery { page: 1, per_page: 10 })
                .await
                .unwrap()
        }
    };

    assert_eq!(list(member()).await.total, 1);
    assert_eq!(list(admin()).await.total, 2);
}

#[tokio::test]
async fn lines_take_the_price_list_price_and_unlisted_skus_are_refused() {
    let sales = Sales::new();
    let draft = sales.create(&member()).await;

    let filled = sales.add_line(&member(), draft.id, "cd-2", None).await.unwrap();
    assert_eq!(
        filled.lines[0].unit_price_minor, 990,
        "the customer never picks the price"
    );

    let unlisted = sales.add_line(&member(), draft.id, "ZZ-9", None).await.unwrap_err();
    assert_eq!(unlisted.code(), "sales.sku_not_for_sale");
    assert_eq!(
        sales
            .orders
            .find(OrderId::new(draft.id))
            .await
            .unwrap()
            .unwrap()
            .lines()
            .len(),
        1,
        "the refused line was not stored"
    );
}

#[tokio::test]
async fn a_departed_customers_drafts_are_cancelled_once_and_their_placed_orders_kept() {
    let sales = Sales::new();
    let first = sales.create(&member()).await;
    let placed = sales.create(&member()).await;
    sales.add_line(&member(), placed.id, "AB-1", None).await.unwrap();
    sales.place(&member(), placed.id).await.unwrap();
    let someone_elses = sales
        .create(&Actor {
            id: Uuid::from_u128(0xC2),
            is_admin: false,
        })
        .await;

    let cancelled = sales.cancel_drafts_of(&Actor::system(), member().id).await.unwrap();
    assert_eq!(cancelled.cancelled, [first.id]);

    let status = |id| {
        let orders = sales.orders.clone();
        async move { orders.find(OrderId::new(id)).await.unwrap().unwrap().status().as_str() }
    };
    assert_eq!(status(first.id).await, "cancelled");
    assert_eq!(status(placed.id).await, "placed");
    assert_eq!(status(someone_elses.id).await, "draft");
    assert!(sales.events.all().contains(&OrderEvent::Cancelled {
        order_id: OrderId::new(first.id),
        customer: CustomerId::new(member().id),
    }));

    let again = sales.cancel_drafts_of(&Actor::system(), member().id).await.unwrap();
    assert!(again.cancelled.is_empty(), "a second run finds nothing left to cancel");
}

#[tokio::test]
async fn only_admins_cancel_someone_elses_drafts() {
    let sales = Sales::new();
    let draft = sales.create(&member()).await;

    assert!(matches!(
        sales.cancel_drafts_of(&member(), member().id).await,
        Err(ApplicationError::Forbidden)
    ));
    assert_eq!(
        sales
            .orders
            .find(OrderId::new(draft.id))
            .await
            .unwrap()
            .unwrap()
            .status()
            .as_str(),
        "draft"
    );
}

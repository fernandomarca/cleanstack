use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use uuid::Uuid;

#[model(table = "orders")]
pub struct OrderModel {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub placed_at: Option<Timestamp>,
    pub cancelled_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "order_lines")]
pub struct OrderLineModel {
    pub id: Uuid,
    pub order_id: Uuid,
    pub position: i32,
    pub sku: String,
    pub quantity: i32,
    pub unit_price_minor: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A SKU's price in one currency: the sales price list.
#[model(table = "prices")]
pub struct PriceModel {
    pub id: Uuid,
    pub sku: String,
    pub currency: String,
    pub unit_price_minor: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(PriceModel)]
pub struct PriceFactory;

impl PriceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<PriceModel> {
        create!(PriceModel {
            sku: fake.unique().alphanumeric(8).to_uppercase(),
            currency: "BRL",
            unit_price_minor: fake.number(100..=99_999_i64),
        })
    }
}

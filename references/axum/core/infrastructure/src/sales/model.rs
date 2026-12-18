//! The `orders`, `order_lines` and `prices` tables as SeaORM entities, written by hand in
//! the shape the generators write (ADR 0008): one module per entity, and the
//! `ActiveModel` never leaves this crate.

pub mod order {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "orders")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub customer_id: Uuid,
        #[sea_orm(column_type = "String(StringLen::N(3))")]
        pub currency: String,
        #[sea_orm(column_type = "String(StringLen::N(16))")]
        pub status: String,
        /// Counts the stored changes; `SeaOrmOrderRepository::save` refuses stale writes.
        pub version: i64,
        #[sea_orm(column_type = "TimestampWithTimeZone", nullable)]
        pub placed_at: Option<DateTimeUtc>,
        #[sea_orm(column_type = "TimestampWithTimeZone", nullable)]
        pub cancelled_at: Option<DateTimeUtc>,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub created_at: DateTimeUtc,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub updated_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(has_many = "super::order_line::Entity")]
        Lines,
    }

    impl Related<super::order_line::Entity> for Entity {
        fn to() -> RelationDef {
            Relation::Lines.def()
        }
    }

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod order_line {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "order_lines")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub order_id: Uuid,
        pub position: i32,
        #[sea_orm(column_type = "String(StringLen::N(32))")]
        pub sku: String,
        pub quantity: i32,
        pub unit_price_minor: i64,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub created_at: DateTimeUtc,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub updated_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(
            belongs_to = "super::order::Entity",
            from = "Column::OrderId",
            to = "super::order::Column::Id",
            on_delete = "Cascade"
        )]
        Order,
    }

    impl Related<super::order::Entity> for Entity {
        fn to() -> RelationDef {
            Relation::Order.def()
        }
    }

    impl ActiveModelBehavior for ActiveModel {}
}

/// A SKU's price in one currency: the sales price list.
pub mod price {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "prices")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        #[sea_orm(column_type = "String(StringLen::N(32))")]
        pub sku: String,
        #[sea_orm(column_type = "String(StringLen::N(3))")]
        pub currency: String,
        pub unit_price_minor: i64,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub created_at: DateTimeUtc,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub updated_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub use order::Model as OrderModel;
pub use order_line::Model as OrderLineModel;
pub use price::Model as PriceModel;

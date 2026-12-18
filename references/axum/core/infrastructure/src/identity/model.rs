//! The `users` table as a SeaORM entity, written by hand in the shape the generators
//! write (ADR 0008): one module per entity, `Model` for rows read, `ActiveModel` for
//! writes, and the `ActiveModel` never leaves this crate.

pub mod user {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "users")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
        #[sea_orm(unique)]
        pub email: String,
        #[sea_orm(column_type = "TimestampWithTimeZone", nullable)]
        pub email_verified_at: Option<DateTimeUtc>,
        pub password: String,
        #[sea_orm(column_type = "String(StringLen::N(16))", default_value = "member")]
        pub role: String,
        #[sea_orm(column_type = "String(StringLen::N(100))", nullable)]
        pub remember_token: Option<String>,
        #[sea_orm(column_type = "String(StringLen::N(64))", nullable, unique)]
        pub api_token: Option<String>,
        /// Counts the stored changes; `SeaOrmUserRepository::save` refuses stale writes with it.
        #[sea_orm(default_value = 1)]
        pub version: i64,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub created_at: DateTimeUtc,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub updated_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}

    impl Model {
        pub fn is_admin(&self) -> bool {
            self.role == "admin"
        }
    }
}

/// A stored user row, for the edge's authentication lookups. Writes go through the
/// repository port, never through this type.
pub use user::Model as UserModel;

use std::fmt;

use jiff::Timestamp;
use uuid::Uuid;

use super::{Currency, Money};
use crate::shared::{DomainRule, RuleKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(value: Uuid) -> Self {
        Self(value)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for OrderId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Who placed the order. Sales knows customers only by id: it never imports the identity context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CustomerId(Uuid);

impl CustomerId {
    pub fn new(value: Uuid) -> Self {
        Self(value)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

/// A stock keeping unit: 1 to 32 uppercase letters, digits or dashes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sku(String);

impl Sku {
    pub const MAX_LENGTH: usize = 32;

    pub fn parse(value: &str) -> Result<Self, OrderError> {
        let value = value.trim().to_uppercase();
        let allowed =
            |character: char| character.is_ascii_uppercase() || character.is_ascii_digit() || character == '-';

        if value.is_empty() || value.len() > Self::MAX_LENGTH || !value.chars().all(allowed) {
            return Err(OrderError::InvalidSku);
        }

        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity(u32);

impl Quantity {
    pub const MAX: u32 = 999;

    pub fn new(value: u32) -> Result<Self, OrderError> {
        if value == 0 || value > Self::MAX {
            return Err(OrderError::InvalidQuantity);
        }

        Ok(Self(value))
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLine {
    sku: Sku,
    quantity: Quantity,
    unit_price: Money,
}

impl OrderLine {
    pub fn new(sku: Sku, quantity: Quantity, unit_price: Money) -> Self {
        Self {
            sku,
            quantity,
            unit_price,
        }
    }

    pub fn sku(&self) -> &Sku {
        &self.sku
    }

    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    pub fn unit_price(&self) -> Money {
        self.unit_price
    }

    pub fn subtotal(&self) -> Result<Money, OrderError> {
        self.unit_price.times(self.quantity.value())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Draft,
    Placed,
    Cancelled,
}

impl OrderStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Placed => "placed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "draft" => Some(Self::Draft),
            "placed" => Some(Self::Placed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderEvent {
    Drafted {
        order_id: OrderId,
        customer: CustomerId,
    },
    Placed {
        order_id: OrderId,
        customer: CustomerId,
        total: Money,
    },
    Cancelled {
        order_id: OrderId,
        customer: CustomerId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OrderError {
    #[error("The SKU must have 1 to 32 letters, digits or dashes.")]
    InvalidSku,
    #[error("The quantity must be between 1 and 999.")]
    InvalidQuantity,
    #[error("The price cannot be negative.")]
    NegativePrice,
    #[error("The currency must be BRL, EUR or USD.")]
    UnsupportedCurrency,
    #[error("The price must be in the order's currency.")]
    CurrencyMismatch,
    #[error("The amount is too large.")]
    AmountTooLarge,
    #[error("This SKU has no price in the order's currency.")]
    NotForSale,
    #[error("An order may have at most 20 lines.")]
    TooManyLines,
    #[error("Only draft orders can be changed.")]
    NotDraft,
    #[error("An order needs at least one line to be placed.")]
    Empty,
    #[error("The order is already cancelled.")]
    AlreadyCancelled,
}

impl DomainRule for OrderError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidSku => "sales.invalid_sku",
            Self::InvalidQuantity => "sales.invalid_quantity",
            Self::NegativePrice => "sales.negative_price",
            Self::UnsupportedCurrency => "sales.unsupported_currency",
            Self::CurrencyMismatch => "sales.currency_mismatch",
            Self::AmountTooLarge => "sales.amount_too_large",
            Self::NotForSale => "sales.sku_not_for_sale",
            Self::TooManyLines => "sales.too_many_lines",
            Self::NotDraft => "sales.order_not_draft",
            Self::Empty => "sales.order_empty",
            Self::AlreadyCancelled => "sales.order_already_cancelled",
        }
    }

    fn kind(&self) -> RuleKind {
        match self {
            Self::InvalidSku | Self::NotForSale => RuleKind::InvalidInput { field: "sku" },
            Self::InvalidQuantity => RuleKind::InvalidInput { field: "quantity" },
            Self::NegativePrice | Self::AmountTooLarge => RuleKind::InvalidInput { field: "unit_price" },
            Self::UnsupportedCurrency | Self::CurrencyMismatch => RuleKind::InvalidInput { field: "currency" },
            Self::TooManyLines | Self::NotDraft | Self::Empty | Self::AlreadyCancelled => RuleKind::Conflict,
        }
    }
}

/// The order aggregate root: every change to its lines goes through it, so its invariants hold.
///
/// `version` counts the stored changes; repositories use it to refuse stale writes.
#[derive(Debug)]
pub struct Order {
    id: OrderId,
    customer: CustomerId,
    currency: Currency,
    status: OrderStatus,
    lines: Vec<OrderLine>,
    placed_at: Option<Timestamp>,
    cancelled_at: Option<Timestamp>,
    version: u64,
    events: Vec<OrderEvent>,
}

impl Order {
    pub const MAX_LINES: usize = 20;

    pub fn draft(id: OrderId, customer: CustomerId, currency: Currency) -> Self {
        Self {
            id,
            customer,
            currency,
            status: OrderStatus::Draft,
            lines: Vec::new(),
            placed_at: None,
            cancelled_at: None,
            version: 0,
            events: vec![OrderEvent::Drafted { order_id: id, customer }],
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        id: OrderId,
        customer: CustomerId,
        currency: Currency,
        status: OrderStatus,
        lines: Vec<OrderLine>,
        placed_at: Option<Timestamp>,
        cancelled_at: Option<Timestamp>,
        version: u64,
    ) -> Self {
        Self {
            id,
            customer,
            currency,
            status,
            lines,
            placed_at,
            cancelled_at,
            version,
            events: Vec::new(),
        }
    }

    /// Adds a line, or raises the quantity of the line with the same SKU.
    pub fn add_line(&mut self, sku: Sku, quantity: Quantity, unit_price: Money) -> Result<(), OrderError> {
        self.ensure_draft()?;

        if unit_price.currency() != self.currency {
            return Err(OrderError::CurrencyMismatch);
        }

        if let Some(line) = self.lines.iter_mut().find(|line| line.sku == sku) {
            line.quantity = Quantity::new(line.quantity.value() + quantity.value())?;
            line.unit_price = unit_price;
        } else {
            if self.lines.len() == Self::MAX_LINES {
                return Err(OrderError::TooManyLines);
            }

            self.lines.push(OrderLine::new(sku, quantity, unit_price));
        }

        self.total()?;

        Ok(())
    }

    pub fn place(&mut self, now: Timestamp) -> Result<(), OrderError> {
        self.ensure_draft()?;

        if self.lines.is_empty() {
            return Err(OrderError::Empty);
        }

        let total = self.total()?;
        self.status = OrderStatus::Placed;
        self.placed_at = Some(now);
        self.events.push(OrderEvent::Placed {
            order_id: self.id,
            customer: self.customer,
            total,
        });

        Ok(())
    }

    pub fn cancel(&mut self, now: Timestamp) -> Result<(), OrderError> {
        if self.status == OrderStatus::Cancelled {
            return Err(OrderError::AlreadyCancelled);
        }

        self.status = OrderStatus::Cancelled;
        self.cancelled_at = Some(now);
        self.events.push(OrderEvent::Cancelled {
            order_id: self.id,
            customer: self.customer,
        });

        Ok(())
    }

    pub fn total(&self) -> Result<Money, OrderError> {
        self.lines.iter().try_fold(Money::zero(self.currency), |total, line| {
            total.try_add(line.subtotal()?)
        })
    }

    pub fn pull_events(&mut self) -> Vec<OrderEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn is_owned_by(&self, customer: CustomerId) -> bool {
        self.customer == customer
    }

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn customer(&self) -> CustomerId {
        self.customer
    }

    pub fn currency(&self) -> Currency {
        self.currency
    }

    pub fn status(&self) -> OrderStatus {
        self.status
    }

    pub fn lines(&self) -> &[OrderLine] {
        &self.lines
    }

    pub fn placed_at(&self) -> Option<Timestamp> {
        self.placed_at
    }

    pub fn cancelled_at(&self) -> Option<Timestamp> {
        self.cancelled_at
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    fn ensure_draft(&self) -> Result<(), OrderError> {
        if self.status != OrderStatus::Draft {
            return Err(OrderError::NotDraft);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Order {
        let mut order = Order::draft(
            OrderId::new(Uuid::from_u128(1)),
            CustomerId::new(Uuid::from_u128(9)),
            Currency::Brl,
        );
        order.pull_events();
        order
    }

    fn price(minor: i64) -> Money {
        Money::new(minor, Currency::Brl).unwrap()
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_800_000_000).unwrap()
    }

    #[test]
    fn lines_with_the_same_sku_are_merged() {
        let mut order = order();

        order
            .add_line(Sku::parse("ab-1").unwrap(), Quantity::new(2).unwrap(), price(1000))
            .unwrap();
        order
            .add_line(Sku::parse("AB-1").unwrap(), Quantity::new(1).unwrap(), price(1000))
            .unwrap();
        order
            .add_line(Sku::parse("CD-2").unwrap(), Quantity::new(1).unwrap(), price(250))
            .unwrap();

        assert_eq!(order.lines().len(), 2);
        assert_eq!(order.lines()[0].quantity().value(), 3);
        assert_eq!(order.total().unwrap().minor(), 3250);
    }

    #[test]
    fn lines_must_use_the_order_currency() {
        let mut order = order();
        let dollars = Money::new(100, Currency::Usd).unwrap();

        let result = order.add_line(Sku::parse("AB-1").unwrap(), Quantity::new(1).unwrap(), dollars);

        assert_eq!(result, Err(OrderError::CurrencyMismatch));
    }

    #[test]
    fn an_order_holds_at_most_twenty_lines() {
        let mut order = order();

        for index in 0..Order::MAX_LINES {
            order
                .add_line(
                    Sku::parse(&format!("SKU-{index}")).unwrap(),
                    Quantity::new(1).unwrap(),
                    price(1),
                )
                .unwrap();
        }

        let result = order.add_line(Sku::parse("ONE-MORE").unwrap(), Quantity::new(1).unwrap(), price(1));

        assert_eq!(result, Err(OrderError::TooManyLines));
    }

    #[test]
    fn placing_requires_lines_and_freezes_the_order() {
        let mut order = order();
        assert_eq!(order.place(now()), Err(OrderError::Empty));

        order
            .add_line(Sku::parse("AB-1").unwrap(), Quantity::new(2).unwrap(), price(500))
            .unwrap();
        order.place(now()).unwrap();

        assert_eq!(order.status(), OrderStatus::Placed);
        assert_eq!(order.placed_at(), Some(now()));
        assert_eq!(
            order.pull_events(),
            [OrderEvent::Placed {
                order_id: order.id(),
                customer: order.customer(),
                total: price(1000)
            }]
        );
        assert_eq!(
            order.add_line(Sku::parse("CD-2").unwrap(), Quantity::new(1).unwrap(), price(1)),
            Err(OrderError::NotDraft)
        );
        assert_eq!(order.place(now()), Err(OrderError::NotDraft));
    }

    #[test]
    fn cancelling_twice_is_refused() {
        let mut order = order();

        order.cancel(now()).unwrap();

        assert_eq!(order.status(), OrderStatus::Cancelled);
        assert_eq!(order.cancel(now()), Err(OrderError::AlreadyCancelled));
    }

    #[test]
    fn value_objects_validate_their_input() {
        assert_eq!(Sku::parse("bad sku"), Err(OrderError::InvalidSku));
        assert_eq!(Sku::parse(&"A".repeat(33)), Err(OrderError::InvalidSku));
        assert_eq!(Quantity::new(0), Err(OrderError::InvalidQuantity));
        assert_eq!(Quantity::new(1000), Err(OrderError::InvalidQuantity));
    }

    #[test]
    fn merged_quantities_respect_the_limit() {
        let mut order = order();
        order
            .add_line(Sku::parse("AB-1").unwrap(), Quantity::new(999).unwrap(), price(1))
            .unwrap();

        let result = order.add_line(Sku::parse("AB-1").unwrap(), Quantity::new(1).unwrap(), price(1));

        assert_eq!(result, Err(OrderError::InvalidQuantity));
    }
}

use std::fmt;

use super::OrderError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Currency {
    Brl,
    Eur,
    Usd,
}

impl Currency {
    pub fn code(self) -> &'static str {
        match self {
            Self::Brl => "BRL",
            Self::Eur => "EUR",
            Self::Usd => "USD",
        }
    }

    pub fn parse(code: &str) -> Result<Self, OrderError> {
        match code.trim().to_uppercase().as_str() {
            "BRL" => Ok(Self::Brl),
            "EUR" => Ok(Self::Eur),
            "USD" => Ok(Self::Usd),
            _ => Err(OrderError::UnsupportedCurrency),
        }
    }
}

/// An amount in the currency's minor unit (cents), so sums never round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Money {
    minor: i64,
    currency: Currency,
}

impl Money {
    pub fn new(minor: i64, currency: Currency) -> Result<Self, OrderError> {
        if minor < 0 {
            return Err(OrderError::NegativePrice);
        }

        Ok(Self { minor, currency })
    }

    pub fn zero(currency: Currency) -> Self {
        Self { minor: 0, currency }
    }

    pub fn minor(self) -> i64 {
        self.minor
    }

    pub fn currency(self) -> Currency {
        self.currency
    }

    pub fn try_add(self, other: Self) -> Result<Self, OrderError> {
        if self.currency != other.currency {
            return Err(OrderError::CurrencyMismatch);
        }

        let minor = self.minor.checked_add(other.minor).ok_or(OrderError::AmountTooLarge)?;

        Ok(Self {
            minor,
            currency: self.currency,
        })
    }

    pub fn times(self, factor: u32) -> Result<Self, OrderError> {
        let minor = self
            .minor
            .checked_mul(i64::from(factor))
            .ok_or(OrderError::AmountTooLarge)?;

        Ok(Self {
            minor,
            currency: self.currency,
        })
    }
}

impl fmt::Display for Money {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} {}.{:02}",
            self.currency.code(),
            self.minor / 100,
            self.minor % 100
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_adds_and_multiplies_without_rounding() {
        let price = Money::new(1999, Currency::Brl).unwrap();

        assert_eq!(price.times(3).unwrap().minor(), 5997);
        assert_eq!(price.try_add(price).unwrap().to_string(), "BRL 39.98");
    }

    #[test]
    fn money_refuses_mixed_currencies_and_overflow() {
        let real = Money::new(100, Currency::Brl).unwrap();
        let dollar = Money::new(100, Currency::Usd).unwrap();

        assert_eq!(real.try_add(dollar), Err(OrderError::CurrencyMismatch));
        assert_eq!(
            Money::new(i64::MAX, Currency::Brl).unwrap().times(2),
            Err(OrderError::AmountTooLarge)
        );
        assert_eq!(Money::new(-1, Currency::Brl), Err(OrderError::NegativePrice));
    }

    #[test]
    fn currencies_parse_their_codes() {
        assert_eq!(Currency::parse(" usd ").unwrap(), Currency::Usd);
        assert_eq!(Currency::parse("XYZ"), Err(OrderError::UnsupportedCurrency));
    }
}

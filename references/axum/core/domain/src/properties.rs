//! Property-based tests: rules that must hold for any input, not only for hand-picked examples.

use proptest::prelude::*;

use crate::identity::Email;
// cleanstack:skip:start
use crate::sales::{Currency, Money, Quantity, Sku};
// cleanstack:skip:end

proptest! {
    #[test]
    fn an_accepted_email_is_normalized_and_stable(local in "[a-zA-Z0-9._%+-]{1,20}", domain in "[a-zA-Z0-9-]{1,20}\\.[a-zA-Z]{2,6}") {
        let email = Email::parse(&format!("  {local}@{domain} ")).unwrap();

        prop_assert_eq!(email.as_str(), email.as_str().to_lowercase());
        prop_assert_eq!(Email::parse(email.as_str()).unwrap(), email.clone(), "parsing is idempotent");
    }

    #[test]
    fn any_text_without_an_at_sign_is_rejected(text in "[^@]*") {
        prop_assert!(Email::parse(&text).is_err());
    }

    // cleanstack:skip:start
    #[test]
    fn money_addition_is_commutative_and_exact(a in 0i64..1_000_000_000, b in 0i64..1_000_000_000) {
        let a = Money::new(a, Currency::Brl).unwrap();
        let b = Money::new(b, Currency::Brl).unwrap();

        prop_assert_eq!(a.try_add(b).unwrap(), b.try_add(a).unwrap());
        prop_assert_eq!(a.try_add(b).unwrap().minor(), a.minor() + b.minor());
    }

    #[test]
    fn multiplying_equals_repeated_addition(minor in 0i64..1_000_000, factor in 1u32..50) {
        let price = Money::new(minor, Currency::Usd).unwrap();
        let repeated = (1..factor).try_fold(price, |total, _| total.try_add(price)).unwrap();

        prop_assert_eq!(price.times(factor).unwrap(), repeated);
    }

    #[test]
    fn quantities_accept_exactly_one_to_999(value in any::<u32>()) {
        prop_assert_eq!(Quantity::new(value).is_ok(), (1..=Quantity::MAX).contains(&value));
    }

    #[test]
    fn accepted_skus_are_uppercase_and_short(text in "[a-zA-Z0-9-]{1,40}") {
        match Sku::parse(&text) {
            Ok(sku) => {
                prop_assert_eq!(sku.as_str(), text.to_uppercase());
                prop_assert!(sku.as_str().len() <= Sku::MAX_LENGTH);
            }
            Err(_) => prop_assert!(text.len() > Sku::MAX_LENGTH),
        }
    }
    // cleanstack:skip:end
}

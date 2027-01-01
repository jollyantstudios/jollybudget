//! String enums as YNAB 4 writes them. Each has an `Other` variant so a value this
//! code doesn't know survives a read and a later write unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

macro_rules! string_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vm])* $variant,)+
            /// A value not known to this version of the code, kept verbatim.
            Other(String),
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $($name::$variant => $s,)+
                    $name::Other(s) => s,
                }
            }
        }

        impl FromStr for $name {
            type Err = std::convert::Infallible;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ok(match s {
                    $($s => $name::$variant,)+
                    other => $name::Other(other.to_string()),
                })
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                Ok(s.parse().unwrap_or_else(|never| match never {}))
            }
        }
    };
}

string_enum!(
    /// Account kinds. Debt kinds (credit card, line of credit, mortgage, other liability)
    /// matter for Pre-YNAB Debt handling.
    AccountType {
        Checking = "Checking",
        Savings = "Savings",
        CreditCard = "CreditCard",
        Cash = "Cash",
        LineOfCredit = "LineofCredit",
        Paypal = "Paypal",
        MerchantAccount = "MerchantAccount",
        InvestmentAccount = "InvestmentAccount",
        Mortgage = "Mortgage",
        OtherAsset = "OtherAsset",
        OtherLiability = "OtherLiability",
    }
);

impl AccountType {
    pub fn is_debt(&self) -> bool {
        matches!(
            self,
            AccountType::CreditCard
                | AccountType::LineOfCredit
                | AccountType::Mortgage
                | AccountType::OtherLiability
        )
    }
}

string_enum!(
    Cleared {
        Uncleared = "Uncleared",
        Cleared = "Cleared",
        Reconciled = "Reconciled",
    }
);

impl Cleared {
    /// Cleared or reconciled: counts toward the cleared balance.
    pub fn is_cleared(&self) -> bool {
        matches!(self, Cleared::Cleared | Cleared::Reconciled)
    }
}

string_enum!(
    /// What happens to a negative category balance at month end.
    OverspendingHandling {
        /// Default: the balance resets to zero and the overspending is taken from next month's Available.
        AffectsBuffer = "AffectsBuffer",
        /// The red arrow: the negative balance carries forward in the category.
        Confined = "Confined",
    }
);

string_enum!(
    CategoryType {
        Inflow = "INFLOW",
        Outflow = "OUTFLOW",
    }
);

string_enum!(
    Frequency {
        Once = "Once",
        Daily = "Daily",
        Weekly = "Weekly",
        EveryOtherWeek = "EveryOtherWeek",
        TwiceAMonth = "TwiceAMonth",
        Every4Weeks = "Every4Weeks",
        Monthly = "Monthly",
        EveryOtherMonth = "EveryOtherMonth",
        Every3Months = "Every3Months",
        Every4Months = "Every4Months",
        TwiceAYear = "TwiceAYear",
        Yearly = "Yearly",
        EveryOtherYear = "EveryOtherYear",
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_unknown_values_round_trip() {
        let t: AccountType = serde_json::from_str("\"LineofCredit\"").unwrap();
        assert_eq!(t, AccountType::LineOfCredit);
        assert!(t.is_debt());
        let o: OverspendingHandling = serde_json::from_str("\"SomethingNew\"").unwrap();
        assert_eq!(o, OverspendingHandling::Other("SomethingNew".into()));
        assert_eq!(serde_json::to_string(&o).unwrap(), "\"SomethingNew\"");
    }
}

//! Offline European cash equivalents. All times are UTC Unix milliseconds.
use crate::{EuropeanOption, FinancingCurve, Money, OptionError, OptionSettlement, SpotQuote, SurfacePosition, checked};
use OptionError::Invalid;

/// Independent evidence. Resolve the feed's contract using its own versioned identity.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpiryFixing {
    pub option: EuropeanOption,
    pub source_id: String,
    pub effective_unix_ms: u64,
    pub available_unix_ms: u64,
    pub price: f64,
}

/// Signed economics known at one cutoff. Payment status is outside this model.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionCashflow {
    fixing: ExpiryFixing,
    signed_contracts: f64,
    as_of_unix_ms: u64,
    due_unix_ms: u64,
    native: Money,
    quote_at_fixing: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettlementPv {
    pub model_version: u32,
    pub cashflow: OptionCashflow,
    pub curve_id: String,
    pub discount_factor: f64,
    pub translation_spot: Option<SpotQuote>,
    pub native_pv: Money,
    /// Same discounted amount translated at the expiry rate for attribution.
    pub quote_pv_at_fixing_rate: Money,
    /// Translation change on discounted native units, already in quote_pv.
    pub retranslation: Money,
    pub quote_pv: Money,
}

impl OptionCashflow {
    /// Supply the eligible position, source and due time independently of the fixing.
    pub fn new(position: &SurfacePosition, expected_source: &str, due_unix_ms: u64, fixing: &ExpiryFixing, as_of_unix_ms: u64) -> Result<Self, OptionError> {
        let option = position.option();
        if &fixing.option != option {
            return Err(Invalid("expiry fixing contract mismatch"));
        }
        if expected_source.is_empty() || expected_source.len() > 256 || expected_source.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(Invalid("invalid fixing source"));
        }
        if fixing.source_id != expected_source {
            return Err(Invalid("unexpected fixing source"));
        }
        let expiry = option.expiry_unix_ms();
        if fixing.effective_unix_ms != expiry || due_unix_ms < expiry {
            return Err(Invalid("require effective time = expiry <= payment due"));
        }
        if fixing.available_unix_ms < expiry || fixing.available_unix_ms > as_of_unix_ms {
            return Err(Invalid("require expiry <= fixing availability <= as-of"));
        }
        let signed_contracts = position.signed_contracts();
        let native = option.payoff(fixing.price, signed_contracts)?;
        let quote_at_fixing = match option.settlement() {
            OptionSettlement::Quote => native.clone(),
            OptionSettlement::Base => Money::new(checked("fixing conversion", native.amount() * fixing.price)?, option.pair().quote().clone())?,
        };
        Ok(Self { fixing: fixing.clone(), signed_contracts, as_of_unix_ms, due_unix_ms, native, quote_at_fixing })
    }

    pub fn fixing(&self) -> &ExpiryFixing {
        &self.fixing
    }
    pub fn signed_contracts(&self) -> f64 {
        self.signed_contracts
    }
    pub fn as_of_unix_ms(&self) -> u64 {
        self.as_of_unix_ms
    }
    pub fn due_unix_ms(&self) -> u64 {
        self.due_unix_ms
    }
    pub fn native(&self) -> &Money {
        &self.native
    }
    pub fn quote_at_fixing(&self) -> &Money {
        &self.quote_at_fixing
    }

    /// Strictly future payments only. Supply spot only for base settlement.
    pub fn future_pv(&self, curve: &FinancingCurve, spot: Option<&SpotQuote>) -> Result<SettlementPv, OptionError> {
        let now = self.as_of_unix_ms;
        if self.due_unix_ms <= now {
            return Err(Invalid("payment already due"));
        }
        if curve.currency() != self.native.currency() || curve.as_of_unix_ms() != now {
            return Err(Invalid("settlement curve currency or as-of mismatch"));
        }
        let df = curve.discount(now, self.due_unix_ms)?;
        let native_pv = Money::new(checked("native PV", self.native.amount() * df)?, self.native.currency().clone())?;
        let option = &self.fixing.option;
        let quote = |x| Money::new(x, option.pair().quote().clone());
        let (quote_pv_at_fixing_rate, retranslation, quote_pv) = match (option.settlement(), spot) {
            (OptionSettlement::Quote, None) => (native_pv.clone(), quote(0.0)?, native_pv.clone()),
            (OptionSettlement::Base, Some(s)) if s.pair() == option.pair() && s.as_of_unix_ms() == now => {
                let n = native_pv.amount();
                let f = self.fixing.price;
                (quote(n * f)?, quote(n * (s.price() - f))?, s.convert(&native_pv)?)
            }
            _ => return Err(Invalid("require same-pair as-of spot for base settlement only")),
        };
        Ok(SettlementPv {
            model_version: 1,
            cashflow: self.clone(),
            curve_id: curve.curve_id().into(),
            discount_factor: df,
            translation_spot: spot.cloned(),
            native_pv,
            quote_pv_at_fixing_rate,
            retranslation,
            quote_pv,
        })
    }
}

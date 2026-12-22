//! Explicit discrete funding events for one versioned perpetual contract.
//! Rates are FULL event rates, already normalized/capped by the adapter.
//! Position eligibility and prescribed notional prices are supplied per event.
//! This is not a continuous-accrual venue engine or an accounting ledger.

use std::collections::HashSet;

use crate::{ContractKind, ContractSpec, CryptoError, FundingRate, FundingRateSource, Money, finite, positive};

#[derive(Debug, Clone, PartialEq)]
pub struct FundingEvent {
    event_id: String,
    payment_unix_ms: u64,
    rate: FundingRate,
    signed_contracts: f64,
    notional_price: f64,
}

impl FundingEvent {
    /// `signed_contracts` is the position eligible for this event, not an
    /// order quantity. Zero explicitly represents no eligible position.
    pub fn new(event_id: impl Into<String>, payment_unix_ms: u64, rate: FundingRate, signed_contracts: f64, notional_price: f64) -> Result<Self, CryptoError> {
        let event_id = event_id.into();
        if event_id.is_empty() || event_id.len() > 256 || event_id.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(CryptoError::Invalid("funding event identity must be 1..=256 bytes without whitespace/control characters"));
        }
        finite("eligible contract count", signed_contracts)?;
        positive("funding notional price", notional_price)?;
        Ok(Self { event_id, payment_unix_ms, rate, signed_contracts, notional_price })
    }

    pub fn event_id(&self) -> &str {
        &self.event_id
    }

    pub fn payment_unix_ms(&self) -> u64 {
        self.payment_unix_ms
    }

    pub fn rate(&self) -> FundingRate {
        self.rate
    }

    pub fn signed_contracts(&self) -> f64 {
        self.signed_contracts
    }

    pub fn notional_price(&self) -> f64 {
        self.notional_price
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FundingCashflow {
    pub event: FundingEvent,
    /// To the position holder: positive received, negative paid.
    pub amount: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FundingSchedule {
    contract: ContractSpec,
    as_of_unix_ms: u64,
    events: Vec<FundingEvent>,
}

impl FundingSchedule {
    /// One event per payment timestamp, strictly ordered with unique IDs.
    /// Realized events must be at/before as-of; announced/forecast events
    /// must be later. Rate evidence cannot postdate this snapshot. A realized
    /// label is caller evidence, not proof of an account cash posting.
    pub fn new(contract: ContractSpec, as_of_unix_ms: u64, events: Vec<FundingEvent>) -> Result<Self, CryptoError> {
        if contract.kind() != ContractKind::Perpetual {
            return Err(CryptoError::Invalid("funding schedule requires a perpetual"));
        }
        let mut ids = HashSet::new();
        let mut previous = None;
        for event in &events {
            if !ids.insert(event.event_id()) || previous.is_some_and(|p| event.payment_unix_ms <= p) {
                return Err(CryptoError::Invalid("funding events need unique IDs and strictly increasing payment times"));
            }
            if event.rate.as_of_unix_ms() > as_of_unix_ms {
                return Err(CryptoError::Invalid("funding evidence postdates snapshot"));
            }
            let historical = event.payment_unix_ms <= as_of_unix_ms;
            if historical != (event.rate.source() == FundingRateSource::Realized) {
                return Err(CryptoError::Invalid("funding source disagrees with event timing"));
            }
            event.rate.payment(&contract, event.signed_contracts, event.notional_price)?;
            previous = Some(event.payment_unix_ms);
        }
        Ok(Self { contract, as_of_unix_ms, events })
    }

    pub fn contract(&self) -> &ContractSpec {
        &self.contract
    }

    pub fn as_of_unix_ms(&self) -> u64 {
        self.as_of_unix_ms
    }

    pub fn events(&self) -> &[FundingEvent] {
        &self.events
    }

    /// Select `(start_exclusive, end_inclusive]`. No partial-event accrual,
    /// annualization, inferred timestamps or assumed eight-hour spacing.
    /// This window filters supplied cashflows; it does not infer eligibility
    /// from a trade opened/closed at either boundary, or certify missing data.
    pub fn cashflows(&self, start_exclusive: u64, end_inclusive: u64) -> Result<Vec<FundingCashflow>, CryptoError> {
        if end_inclusive < start_exclusive {
            return Err(CryptoError::Invalid("funding window is reversed"));
        }
        self.events
            .iter()
            .filter(|e| e.payment_unix_ms > start_exclusive && e.payment_unix_ms <= end_inclusive)
            .map(|event| {
                let amount = event.rate.payment(&self.contract, event.signed_contracts, event.notional_price)?;
                Ok(FundingCashflow { event: event.clone(), amount })
            })
            .collect()
    }
}

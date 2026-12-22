//! European expiry payoffs. Multipliers are base units per contract for
//! BOTH quote-settled and base-settled options, unlike inverse futures.

use fq_core::math::BlackError;
pub use fq_core::math::OptionType;
use thiserror::Error;

use crate::{Asset, AssetPair, CryptoError, Money, checked, finite, positive};

#[derive(Debug, Clone, PartialEq, Error)]
pub enum OptionError {
    #[error(transparent)]
    Domain(#[from] CryptoError),
    #[error(transparent)]
    Black(#[from] BlackError),
    #[error("invalid option input: {0}")]
    Invalid(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionSettlement {
    Quote,
    /// Quote intrinsic value divided by the SAME expiry spot fixing.
    Base,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EuropeanOption {
    instrument_id: String,
    specification_version: u64,
    pair: AssetPair,
    kind: OptionType,
    strike: f64,
    expiry_unix_ms: u64,
    base_units_per_contract: f64,
    settlement: OptionSettlement,
}

impl EuropeanOption {
    pub fn new(
        instrument_id: impl Into<String>,
        specification_version: u64,
        pair: AssetPair,
        kind: OptionType,
        strike: f64,
        expiry_unix_ms: u64,
        base_units_per_contract: f64,
    ) -> Result<Self, OptionError> {
        let instrument_id = instrument_id.into();
        if instrument_id.is_empty() || instrument_id.len() > 256 || instrument_id.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(OptionError::Invalid("instrument identity must be 1..=256 bytes without whitespace/control characters"));
        }
        if specification_version == 0 || expiry_unix_ms == 0 {
            return Err(OptionError::Invalid("specification version and expiry must be positive"));
        }
        positive("option strike", strike)?;
        positive("option multiplier", base_units_per_contract)?;
        Ok(Self { instrument_id, specification_version, pair, kind, strike, expiry_unix_ms, base_units_per_contract, settlement: OptionSettlement::Quote })
    }

    pub fn with_settlement(mut self, settlement: OptionSettlement) -> Self {
        self.settlement = settlement;
        self
    }

    pub fn instrument_id(&self) -> &str {
        &self.instrument_id
    }
    pub fn specification_version(&self) -> u64 {
        self.specification_version
    }
    pub fn pair(&self) -> &AssetPair {
        &self.pair
    }
    pub fn kind(&self) -> OptionType {
        self.kind
    }
    pub fn strike(&self) -> f64 {
        self.strike
    }
    pub fn expiry_unix_ms(&self) -> u64 {
        self.expiry_unix_ms
    }
    pub fn base_units_per_contract(&self) -> f64 {
        self.base_units_per_contract
    }
    pub fn settlement(&self) -> OptionSettlement {
        self.settlement
    }

    pub fn settlement_currency(&self) -> &Asset {
        match self.settlement {
            OptionSettlement::Quote => self.pair.quote(),
            OptionSettlement::Base => self.pair.base(),
        }
    }

    /// Expiry economic value, before premiums/fees; not an exercise event.
    pub fn payoff(&self, expiry_spot: f64, signed_contracts: f64) -> Result<Money, OptionError> {
        positive("expiry spot", expiry_spot)?;
        finite("signed option contracts", signed_contracts)?;
        let units = checked("option units", signed_contracts * self.base_units_per_contract)?;
        let intrinsic = (self.kind.sign() * (expiry_spot - self.strike)).max(0.0);
        let per_base = match self.settlement {
            OptionSettlement::Quote => intrinsic,
            OptionSettlement::Base => intrinsic / expiry_spot,
        };
        Ok(Money::new(checked("option payoff", units * per_base)?, self.settlement_currency().clone())?)
    }
}

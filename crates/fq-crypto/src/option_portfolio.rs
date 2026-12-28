//! Sum option PV/Greeks in one quote currency and one market snapshot.
//! Base-settled PVs are converted BEFORE aggregation. Native-currency
//! Greeks are never mixed into quote-currency portfolio risk.

use crate::{EuropeanOption, Money, OptionError, OptionGreeks, OptionMarket, finite};

#[derive(Debug, Clone, PartialEq)]
pub struct OptionPosition {
    option: EuropeanOption,
    volatility: f64,
    signed_contracts: f64,
}

impl OptionPosition {
    pub fn new(option: EuropeanOption, volatility: f64, signed_contracts: f64) -> Result<Self, OptionError> {
        finite("position volatility", volatility)?;
        finite("signed option contracts", signed_contracts)?;
        if volatility < 0.0 {
            return Err(OptionError::Invalid("position volatility must be nonnegative"));
        }
        Ok(Self { option, volatility, signed_contracts })
    }

    pub fn option(&self) -> &EuropeanOption {
        &self.option
    }

    pub fn volatility(&self) -> f64 {
        self.volatility
    }

    pub fn signed_contracts(&self) -> f64 {
        self.signed_contracts
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionPortfolioValue {
    pub model_version: u32,
    pub as_of_unix_ms: u64,
    pub expiry_unix_ms: u64,
    pub positions: usize,
    pub quote_value: Money,
    pub quote_spot_greeks: OptionGreeks,
}

pub fn value_option_portfolio(market: &OptionMarket, positions: &[OptionPosition]) -> Result<OptionPortfolioValue, OptionError> {
    let (mut pv, mut delta, mut gamma, mut vega) = (0.0, 0.0, 0.0, 0.0);
    for position in positions {
        let value = market.value(&position.option, position.volatility, position.signed_contracts)?;
        pv += value.quote_value.amount();
        delta += value.quote_spot_greeks.delta;
        gamma += value.quote_spot_greeks.gamma;
        vega += value.quote_spot_greeks.vega;
    }
    Ok(OptionPortfolioValue {
        model_version: 1,
        as_of_unix_ms: market.spot().as_of_unix_ms(),
        expiry_unix_ms: market.carry().expiry_unix_ms(),
        positions: positions.len(),
        quote_value: Money::new(pv, market.spot().pair().quote().clone())?,
        quote_spot_greeks: OptionGreeks::checked(delta, gamma, vega)?,
    })
}

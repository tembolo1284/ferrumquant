//! Black-76 with explicit financing/discounting and frozen-carry Greeks.
//! Base-settled PV is quote PV / current spot. Its Greeks differentiate
//! that quotient; dividing quote delta/gamma by spot alone is incorrect.

use fq_core::math::black76;

use crate::{CarryFactors, CryptoError, EuropeanOption, Money, OptionError, OptionSettlement, SpotQuote, checked, finite, positive};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OptionGreeks {
    /// PV change per +1 absolute forward/spot price unit, as named by caller.
    pub delta: f64,
    /// Second derivative with respect to that price.
    pub gamma: f64,
    /// PV change per +1.0 absolute annualized volatility; divide by 100 for 1%.
    pub vega: f64,
}

impl OptionGreeks {
    pub(crate) fn checked(delta: f64, gamma: f64, vega: f64) -> Result<Self, OptionError> {
        Ok(Self { delta: checked("option delta", delta)?, gamma: checked("option gamma", gamma)?, vega: checked("option vega", vega)? })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionValuation {
    pub model_version: u32,
    pub instrument_id: String,
    pub specification_version: u64,
    pub as_of_unix_ms: u64,
    pub expiry_unix_ms: u64,
    pub signed_contracts: f64,
    pub forward: f64,
    pub volatility: f64,
    pub time_to_expiry_years: f64,
    pub quote_value: Money,
    pub settlement_value: Money,
    pub quote_forward_greeks: OptionGreeks,
    pub quote_spot_greeks: OptionGreeks,
    pub settlement_spot_greeks: OptionGreeks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionMarket {
    spot: SpotQuote,
    carry: CarryFactors,
    forward: f64,
    time: f64,
}

impl OptionMarket {
    pub fn new(spot: SpotQuote, carry: CarryFactors) -> Result<Self, OptionError> {
        let forward = carry.forward_price(&spot)?;
        let time = (carry.expiry_unix_ms() - carry.as_of_unix_ms()) as f64 / (365.0 * 86_400_000.0);
        Ok(Self { spot, carry, forward, time })
    }

    /// Use an observed/model-supplied forward directly. The implied base
    /// discount factor is a pricing input, not an observed lending yield.
    pub fn from_forward(spot: SpotQuote, expiry_unix_ms: u64, forward: f64, quote_discount: f64) -> Result<Self, OptionError> {
        positive("option forward", forward)?;
        positive("quote discount factor", quote_discount)?;
        let base_discount = checked("implied base discount factor", (forward / spot.price()) * quote_discount)?;
        let carry = CarryFactors::new(spot.pair().clone(), spot.as_of_unix_ms(), expiry_unix_ms, base_discount, quote_discount)?;
        Self::new(spot, carry)
    }

    pub fn spot(&self) -> &SpotQuote {
        &self.spot
    }
    pub fn carry(&self) -> &CarryFactors {
        &self.carry
    }
    pub fn forward(&self) -> f64 {
        self.forward
    }
    pub fn time_to_expiry_years(&self) -> f64 {
        self.time
    }

    pub fn with_spot(&self, price: f64) -> Result<Self, OptionError> {
        Self::new(SpotQuote::new(self.spot.pair().clone(), price, self.spot.as_of_unix_ms())?, self.carry.clone())
    }

    pub(crate) fn check_option(&self, option: &EuropeanOption) -> Result<(), OptionError> {
        if option.pair() != self.spot.pair() {
            return Err(CryptoError::PairMismatch { expected: self.spot.pair().clone(), actual: option.pair().clone() }.into());
        }
        if option.expiry_unix_ms() != self.carry.expiry_unix_ms() {
            return Err(OptionError::Invalid("option expiry differs from the market horizon"));
        }
        Ok(())
    }

    pub fn value(&self, option: &EuropeanOption, volatility: f64, signed_contracts: f64) -> Result<OptionValuation, OptionError> {
        self.check_option(option)?;
        finite("volatility", volatility)?;
        finite("signed option contracts", signed_contracts)?;
        if volatility < 0.0 {
            return Err(OptionError::Invalid("volatility must be nonnegative"));
        }
        let black = black76(option.kind(), self.forward, option.strike(), volatility, self.time)?;
        let units = checked("option units", signed_contracts * option.base_units_per_contract())?;
        let scale = checked("discounted option units", units * self.carry.quote_discount())?;
        let pv = checked("quote option PV", scale * black.price)?;
        let forward_greeks = OptionGreeks::checked(scale * black.delta, scale * black.gamma, scale * black.vega)?;
        let spot = self.spot.price();
        let forward_per_spot = self.forward / spot;
        let spot_greeks =
            OptionGreeks::checked(forward_greeks.delta * forward_per_spot, forward_greeks.gamma * forward_per_spot * forward_per_spot, forward_greeks.vega)?;
        let (native_pv, native_greeks) = match option.settlement() {
            OptionSettlement::Quote => (pv, spot_greeks),
            OptionSettlement::Base => (
                checked("base option PV", pv / spot)?,
                OptionGreeks::checked(
                    (spot_greeks.delta - pv / spot) / spot,
                    (spot_greeks.gamma - 2.0 * spot_greeks.delta / spot + 2.0 * (pv / spot) / spot) / spot,
                    spot_greeks.vega / spot,
                )?,
            ),
        };
        Ok(OptionValuation {
            model_version: 1,
            instrument_id: option.instrument_id().into(),
            specification_version: option.specification_version(),
            as_of_unix_ms: self.spot.as_of_unix_ms(),
            expiry_unix_ms: option.expiry_unix_ms(),
            signed_contracts,
            forward: self.forward,
            volatility,
            time_to_expiry_years: self.time,
            quote_value: Money::new(pv, self.spot.pair().quote().clone())?,
            settlement_value: Money::new(native_pv, option.settlement_currency().clone())?,
            quote_forward_greeks: forward_greeks,
            quote_spot_greeks: spot_greeks,
            settlement_spot_greeks: native_greeks,
        })
    }
}

//! A bounded multi-expiry surface in normalized call-price space:
//! x = K/F, c = C/(DF_quote*F). Common x nodes permit convex call-price
//! interpolation in x and nondecreasing calendar interpolation in time.
//! This is a checked grid under deterministic-carry assumptions, not a
//! smooth calibrated surface or a guarantee about unprovided wings.

use fq_core::math::{black76, shifted_black_implied_vol};

use crate::{EuropeanOption, MarketStrip, Money, OptionError, OptionType, OptionValuation, checked, finite, positive};

pub(crate) const TOLERANCE: f64 = 1e-10;

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceSlice {
    pub expiry_unix_ms: u64,
    pub volatilities: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VolSurface {
    markets: MarketStrip,
    moneyness: Vec<f64>,
    slices: Vec<SurfaceSlice>,
    calls: Vec<Vec<f64>>,
    max_volatility: f64,
}

impl VolSurface {
    pub fn new(markets: MarketStrip, moneyness: Vec<f64>, slices: Vec<SurfaceSlice>, max_volatility: f64) -> Result<Self, OptionError> {
        positive("surface IV bound", max_volatility)?;
        if moneyness.len() < 2 || slices.len() < 2 {
            return Err(OptionError::Invalid("surface requires two strikes and two expiries"));
        }
        let mut calls: Vec<Vec<f64>> = Vec::with_capacity(slices.len());
        let mut previous_expiry = markets.spot().as_of_unix_ms();
        for slice in &slices {
            if slice.expiry_unix_ms <= previous_expiry || slice.volatilities.len() != moneyness.len() {
                return Err(OptionError::Invalid("surface expiries must increase and rows must match the strike grid"));
            }
            let market = markets.market(slice.expiry_unix_ms)?;
            let mut row = Vec::with_capacity(moneyness.len());
            for (&x, &vol) in moneyness.iter().zip(&slice.volatilities) {
                positive("forward moneyness", x)?;
                if !vol.is_finite() || vol < 0.0 || vol > max_volatility {
                    return Err(OptionError::Invalid("surface volatility is outside the IV bracket"));
                }
                row.push(black76(OptionType::Call, 1.0, x, vol, market.time_to_expiry_years())?.price);
            }
            validate_normalized_calls(&moneyness, &row)?;
            if let Some(previous) = calls.last() {
                if row.iter().zip(previous).any(|(now, before)| now + TOLERANCE < *before) {
                    return Err(OptionError::Invalid("surface has a normalized calendar crossing"));
                }
            }
            calls.push(row);
            previous_expiry = slice.expiry_unix_ms;
        }
        Ok(Self { markets, moneyness, slices, calls, max_volatility })
    }

    pub fn markets(&self) -> &MarketStrip {
        &self.markets
    }

    pub fn moneyness(&self) -> &[f64] {
        &self.moneyness
    }

    pub fn slices(&self) -> &[SurfaceSlice] {
        &self.slices
    }

    fn query_moneyness(&self, strike: f64, forward: f64) -> Result<f64, OptionError> {
        positive("surface strike", strike)?;
        let x = positive("query moneyness", strike / forward)?;
        let (low, high) = (self.moneyness[0], self.moneyness[self.moneyness.len() - 1]);
        // Multiplying a node by F and dividing by F can move by one ulp.
        // Only endpoint roundoff is clamped; economic extrapolation fails.
        if x < low && low - x <= 16.0 * f64::EPSILON * low {
            return Ok(low);
        }
        if x > high && x - high <= 16.0 * f64::EPSILON * high {
            return Ok(high);
        }
        Ok(x)
    }

    fn normalized_call(&self, expiry: u64, strike: f64) -> Result<f64, OptionError> {
        let market = self.markets.market(expiry)?;
        let x = self.query_moneyness(strike, market.forward())?;
        let spatial = |row: &[f64]| -> Result<f64, OptionError> {
            match self.moneyness.binary_search_by(|node| node.total_cmp(&x)) {
                Ok(i) => Ok(row[i]),
                Err(i) if i > 0 && i < self.moneyness.len() => {
                    let weight = (x - self.moneyness[i - 1]) / (self.moneyness[i] - self.moneyness[i - 1]);
                    Ok(row[i - 1] + weight * (row[i] - row[i - 1]))
                }
                _ => Err(OptionError::Invalid("query is outside the surface moneyness range")),
            }
        };
        match self.slices.binary_search_by_key(&expiry, |slice| slice.expiry_unix_ms) {
            Ok(i) => spatial(&self.calls[i]),
            Err(i) if i > 0 && i < self.slices.len() => {
                let left = self.slices[i - 1].expiry_unix_ms;
                let right = self.slices[i].expiry_unix_ms;
                let weight = (expiry - left) as f64 / (right - left) as f64;
                let a = spatial(&self.calls[i - 1])?;
                let b = spatial(&self.calls[i])?;
                Ok(a + weight * (b - a))
            }
            _ => Err(OptionError::Invalid("query is outside the surface expiry range")),
        }
    }

    /// Discounted quote PV per ONE base unit.
    pub fn call_price(&self, expiry: u64, strike: f64) -> Result<Money, OptionError> {
        let market = self.markets.market(expiry)?;
        let value = checked("surface call PV", self.normalized_call(expiry, strike)? * market.forward() * market.carry().quote_discount())?;
        Ok(Money::new(value, self.markets.spot().pair().quote().clone())?)
    }

    pub fn volatility(&self, expiry: u64, strike: f64) -> Result<f64, OptionError> {
        let market = self.markets.market(expiry)?;
        let price = self.normalized_call(expiry, strike)?;
        Ok(shifted_black_implied_vol(
            OptionType::Call,
            1.0,
            self.query_moneyness(strike, market.forward())?,
            market.time_to_expiry_years(),
            0.0,
            price,
            self.max_volatility,
        )?)
    }

    /// Reported Greeks freeze the resolved IV; scenarios requery the surface.
    pub fn value(&self, option: &EuropeanOption, signed_contracts: f64) -> Result<OptionValuation, OptionError> {
        let market = self.markets.market(option.expiry_unix_ms())?;
        market.check_option(option)?;
        market.value(option, self.volatility(option.expiry_unix_ms(), option.strike())?, signed_contracts)
    }

    /// Keep normalized smile coordinates fixed: sticky forward moneyness.
    pub fn with_markets(&self, markets: MarketStrip) -> Result<Self, OptionError> {
        if markets.spot().pair() != self.markets.spot().pair() || markets.spot().as_of_unix_ms() != self.markets.spot().as_of_unix_ms() {
            return Err(OptionError::Invalid("replacement markets must retain pair and as-of"));
        }
        Self::new(markets, self.moneyness.clone(), self.slices.clone(), self.max_volatility)
    }

    /// Shift nodal annualized volatility, then recheck all grid constraints.
    pub fn with_volatility_shift(&self, shift: f64) -> Result<Self, OptionError> {
        finite("volatility shift", shift)?;
        let slices = self
            .slices
            .iter()
            .map(|slice| SurfaceSlice { expiry_unix_ms: slice.expiry_unix_ms, volatilities: slice.volatilities.iter().map(|vol| vol + shift).collect() })
            .collect();
        Self::new(self.markets.clone(), self.moneyness.clone(), slices, self.max_volatility)
    }
}

pub(crate) fn validate_normalized_calls(x: &[f64], calls: &[f64]) -> Result<(), OptionError> {
    if x.len() < 2 || x.len() != calls.len() {
        return Err(OptionError::Invalid("invalid call grid shape"));
    }
    let mut previous_x = 0.0;
    let mut previous_call = 1.0; // Known zero-strike boundary.
    let mut previous_slope = -1.0;
    for (&strike, &price) in x.iter().zip(calls) {
        positive("normalized strike", strike)?;
        finite("normalized call price", price)?;
        if strike <= previous_x || price < (1.0 - strike).max(0.0) - TOLERANCE || price >= 1.0 {
            return Err(OptionError::Invalid("normalized strike order or call bounds violated"));
        }
        let slope = checked("normalized call slope", (price - previous_call) / (strike - previous_x))?;
        if !(-1.0 - TOLERANCE..=TOLERANCE).contains(&slope) || slope + TOLERANCE < previous_slope {
            return Err(OptionError::Invalid("call grid violates vertical-spread or convexity bounds"));
        }
        previous_x = strike;
        previous_call = price;
        previous_slope = slope;
    }
    if previous_call > TOLERANCE && previous_slope >= 0.0 {
        return Err(OptionError::Invalid("positive flat call tail cannot tend to zero"));
    }
    Ok(())
}

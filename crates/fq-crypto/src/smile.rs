//! Single-expiry smile with piecewise-linear discounted CALL-price
//! interpolation. Grid prices must decrease with strike and have increasing
//! slopes in [-DF_quote, 0], to a 1e-10 * DF_quote numerical tolerance.
//! No wings, calendar interpolation, or calibrated smile dynamics are implied.

use fq_core::math::black76;

use crate::{EuropeanOption, Money, OptionError, OptionMarket, OptionType, OptionValuation, checked, implied_volatility, positive};

#[derive(Debug, Clone, PartialEq)]
pub struct VolSmile {
    market: OptionMarket,
    nodes: Vec<(f64, f64)>,
    calls: Vec<f64>,
    max_volatility: f64,
}

impl VolSmile {
    pub fn new(market: OptionMarket, nodes: &[(f64, f64)], max_volatility: f64) -> Result<Self, OptionError> {
        positive("smile IV bound", max_volatility)?;
        if nodes.len() < 2 {
            return Err(OptionError::Invalid("smile requires at least two ordered strikes"));
        }
        let discount = market.carry().quote_discount();
        let tolerance = 1e-10 * discount;
        let mut calls = Vec::with_capacity(nodes.len());
        let mut previous_slope: Option<f64> = None;
        for (i, &(strike, vol)) in nodes.iter().enumerate() {
            positive("smile strike", strike)?;
            if !vol.is_finite() || vol < 0.0 || vol > max_volatility {
                return Err(OptionError::Invalid("smile volatility must be finite and within the IV bracket"));
            }
            if i > 0 && strike <= nodes[i - 1].0 {
                return Err(OptionError::Invalid("smile strikes must be strictly increasing"));
            }
            let price = checked("smile call price", discount * black76(OptionType::Call, market.forward(), strike, vol, market.time_to_expiry_years())?.price)?;
            if price >= discount * market.forward() {
                return Err(OptionError::Invalid("smile price reaches the finite-IV upper bound"));
            }
            if i > 0 {
                let slope = checked("smile call slope", (price - calls[i - 1]) / (strike - nodes[i - 1].0))?;
                if slope < -discount - tolerance || slope > tolerance || previous_slope.is_some_and(|previous| slope + tolerance < previous) {
                    return Err(OptionError::Invalid("smile grid violates call-spread or butterfly bounds"));
                }
                previous_slope = Some(slope);
            }
            calls.push(price);
        }
        Ok(Self { market, nodes: nodes.to_vec(), calls, max_volatility })
    }

    pub fn market(&self) -> &OptionMarket {
        &self.market
    }

    /// Discounted quote-currency price per ONE base unit, not per contract.
    pub fn call_price(&self, strike: f64) -> Result<Money, OptionError> {
        positive("smile query strike", strike)?;
        let price = match self.nodes.binary_search_by(|node| node.0.total_cmp(&strike)) {
            Ok(i) => self.calls[i],
            Err(i) if i > 0 && i < self.nodes.len() => {
                let weight = (strike - self.nodes[i - 1].0) / (self.nodes[i].0 - self.nodes[i - 1].0);
                self.calls[i - 1] + weight * (self.calls[i] - self.calls[i - 1])
            }
            _ => return Err(OptionError::Invalid("strike is outside the supplied smile range")),
        };
        Ok(Money::new(checked("interpolated call price", price)?, self.market.spot().pair().quote().clone())?)
    }

    pub fn volatility(&self, strike: f64) -> Result<f64, OptionError> {
        let price = self.call_price(strike)?;
        if let Ok(i) = self.nodes.binary_search_by(|node| node.0.total_cmp(&strike)) {
            return Ok(self.nodes[i].1);
        }
        let option =
            EuropeanOption::new("smile:call", 1, self.market.spot().pair().clone(), OptionType::Call, strike, self.market.carry().expiry_unix_ms(), 1.0)?;
        implied_volatility(&option, &self.market, &price, self.max_volatility)
    }

    /// Greeks freeze the resolved strike volatility; no skew dynamics.
    pub fn value(&self, option: &EuropeanOption, signed_contracts: f64) -> Result<OptionValuation, OptionError> {
        self.market.check_option(option)?;
        self.market.value(option, self.volatility(option.strike())?, signed_contracts)
    }
}

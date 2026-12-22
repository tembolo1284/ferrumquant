//! Independent same-time option PV scenarios. Repricing uses sticky forward
//! moneyness; there is no elapsed-time roll or accounting cashflow application.

use crate::{Money, OptionError, SurfaceBookValue, SurfacePosition, VolSurface, checked, finite, positive, value_option_book};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    name: String,
    spot_multiplier: f64,
    quote_rate_shift: f64,
    volatility_shift: f64,
}

impl Scenario {
    /// Rate shifts are annual continuously-compounded fractions; volatility
    /// shifts are absolute annualized fractions (0.01 = one volatility point).
    pub fn new(name: impl Into<String>, spot_multiplier: f64, quote_rate_shift: f64, volatility_shift: f64) -> Result<Self, OptionError> {
        let name = name.into();
        if name.is_empty() || name.len() > 128 || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(OptionError::Invalid("scenario name must be 1..=128 bytes without whitespace/control characters"));
        }
        positive("scenario spot multiplier", spot_multiplier)?;
        finite("scenario quote rate shift", quote_rate_shift)?;
        finite("scenario volatility shift", volatility_shift)?;
        Ok(Self { name, spot_multiplier, quote_rate_shift, volatility_shift })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn spot_multiplier(&self) -> f64 {
        self.spot_multiplier
    }

    pub fn quote_rate_shift(&self) -> f64 {
        self.quote_rate_shift
    }

    pub fn volatility_shift(&self) -> f64 {
        self.volatility_shift
    }

    pub fn apply(&self, surface: &VolSurface) -> Result<VolSurface, OptionError> {
        let markets = surface.markets().shocked(self.spot_multiplier, self.quote_rate_shift)?;
        surface.with_markets(markets)?.with_volatility_shift(self.volatility_shift)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioResult {
    pub scenario: Scenario,
    pub base_quote_value: Money,
    pub shocked: SurfaceBookValue,
    pub quote_pnl: Money,
}

pub fn run_scenarios(surface: &VolSurface, positions: &[SurfacePosition], scenarios: &[Scenario]) -> Result<Vec<ScenarioResult>, OptionError> {
    let mut names = HashSet::new();
    if scenarios.iter().any(|scenario| !names.insert(scenario.name())) {
        return Err(OptionError::Invalid("scenario names must be unique"));
    }
    let base = value_option_book(surface, positions)?;
    let mut results = Vec::with_capacity(scenarios.len());
    for scenario in scenarios {
        let shocked = value_option_book(&scenario.apply(surface)?, positions)?;
        let pnl = Money::new(checked("scenario P&L", shocked.quote_value.amount() - base.quote_value.amount())?, base.quote_value.currency().clone())?;
        results.push(ScenarioResult { scenario: scenario.clone(), base_quote_value: base.quote_value.clone(), shocked, quote_pnl: pnl });
    }
    Ok(results)
}

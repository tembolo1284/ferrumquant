//! Multi-expiry option books for one pair/spot/as-of snapshot.

use crate::{EuropeanOption, Money, OptionError, OptionGreeks, OptionValuation, VolSurface, checked, finite};

#[derive(Debug, Clone, PartialEq)]
pub struct SurfacePosition {
    option: EuropeanOption,
    signed_contracts: f64,
}

impl SurfacePosition {
    pub fn new(option: EuropeanOption, signed_contracts: f64) -> Result<Self, OptionError> {
        finite("surface position contracts", signed_contracts)?;
        Ok(Self { option, signed_contracts })
    }

    pub fn option(&self) -> &EuropeanOption {
        &self.option
    }

    pub fn signed_contracts(&self) -> f64 {
        self.signed_contracts
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceBookValue {
    pub model_version: u32,
    pub as_of_unix_ms: u64,
    pub quote_value: Money,
    /// Sum of frozen-IV spot Greeks; not a surface-dynamics delta.
    pub quote_spot_greeks: OptionGreeks,
    pub legs: Vec<OptionValuation>,
}

pub fn value_option_book(surface: &VolSurface, positions: &[SurfacePosition]) -> Result<SurfaceBookValue, OptionError> {
    aggregate(surface, positions.iter().map(|p| surface.value(&p.option, p.signed_contracts)))
}

pub(crate) fn aggregate(
    surface: &VolSurface,
    values: impl ExactSizeIterator<Item = Result<OptionValuation, OptionError>>,
) -> Result<SurfaceBookValue, OptionError> {
    let (mut pv, mut delta, mut gamma, mut vega) = (0.0, 0.0, 0.0, 0.0);
    let mut legs = Vec::with_capacity(values.len());
    for value in values {
        let value = value?;
        pv = checked("book PV", pv + value.quote_value.amount())?;
        delta += value.quote_spot_greeks.delta;
        gamma += value.quote_spot_greeks.gamma;
        vega += value.quote_spot_greeks.vega;
        legs.push(value);
    }
    Ok(SurfaceBookValue {
        model_version: 1,
        as_of_unix_ms: surface.markets().spot().as_of_unix_ms(),
        quote_value: Money::new(pv, surface.markets().spot().pair().quote().clone())?,
        quote_spot_greeks: OptionGreeks::checked(delta, gamma, vega)?,
        legs,
    })
}

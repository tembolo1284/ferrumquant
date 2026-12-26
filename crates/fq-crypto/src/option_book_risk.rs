//! One-pair multi-expiry option risk with frozen resolved IV per leg.
//! Expiry buckets are analytical maturity buckets, not market-quote DV01.

use std::collections::BTreeMap;

use crate::{AssetPair, CarryGreeks, Money, OptionError, OptionGreeks, OptionRisk, SurfacePosition, VolSurface, checked};

#[derive(Debug, Clone, PartialEq)]
pub struct ExpiryRisk {
    pub expiry_unix_ms: u64,
    pub quote_value: Money,
    pub quote_spot_greeks: OptionGreeks,
    pub quote_carry_greeks: CarryGreeks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionBookRisk {
    pub model_version: u32,
    pub as_of_unix_ms: u64,
    pub pair: AssetPair,
    pub quote_value: Money,
    pub quote_spot_greeks: OptionGreeks,
    pub quote_carry_greeks: CarryGreeks,
    /// Strictly increasing expiry order; no mixing of native currencies.
    pub expiries: Vec<ExpiryRisk>,
    /// Input order, with contract identity and native settlement risk retained.
    pub legs: Vec<OptionRisk>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Totals {
    pv: f64,
    spot: OptionGreeks,
    carry: CarryGreeks,
}

impl Totals {
    fn add(&mut self, risk: &OptionRisk) -> Result<(), OptionError> {
        self.pv = checked("risk book PV sum", self.pv + risk.valuation.quote_value.amount())?;
        let spot = risk.valuation.quote_spot_greeks;
        self.spot = OptionGreeks::checked(self.spot.delta + spot.delta, self.spot.gamma + spot.gamma, self.spot.vega + spot.vega)?;
        let carry = risk.quote_carry_greeks;
        self.carry = CarryGreeks::checked(
            self.carry.theta_per_year + carry.theta_per_year,
            self.carry.base_rho + carry.base_rho,
            self.carry.quote_rho + carry.quote_rho,
        )?;
        Ok(())
    }
}

/// Resolve each strike's surface IV once, then freeze it for differential
/// risk. Summed rhos represent parallel shifts in effective maturity rates;
/// they include the induced forward change. Rebuilding/requerying a smile
/// can produce different sensitivities. Theta sums local flat-carry decay.
pub fn risk_option_book(surface: &VolSurface, positions: &[SurfacePosition]) -> Result<OptionBookRisk, OptionError> {
    let pair = surface.markets().spot().pair().clone();
    let mut total = Totals::default();
    let mut buckets: BTreeMap<u64, Totals> = BTreeMap::new();
    let mut legs = Vec::with_capacity(positions.len());
    for position in positions {
        let option = position.option();
        let market = surface.markets().market(option.expiry_unix_ms())?;
        market.check_option(option)?;
        let volatility = surface.volatility(option.expiry_unix_ms(), option.strike())?;
        let risk = market.risk(option, volatility, position.signed_contracts())?;
        total.add(&risk)?;
        buckets.entry(option.expiry_unix_ms()).or_default().add(&risk)?;
        legs.push(risk);
    }
    let expiries = buckets
        .into_iter()
        .map(|(expiry_unix_ms, totals)| {
            Ok(ExpiryRisk {
                expiry_unix_ms,
                quote_value: Money::new(totals.pv, pair.quote().clone())?,
                quote_spot_greeks: totals.spot,
                quote_carry_greeks: totals.carry,
            })
        })
        .collect::<Result<Vec<_>, OptionError>>()?;
    Ok(OptionBookRisk {
        model_version: 1,
        as_of_unix_ms: surface.markets().spot().as_of_unix_ms(),
        quote_value: Money::new(total.pv, pair.quote().clone())?,
        quote_spot_greeks: total.spot,
        quote_carry_greeks: total.carry,
        pair,
        expiries,
        legs,
    })
}

//! Exact midpoint forward-node extraction with an explicit quote-DF anchor.
//! An implied base factor is a pricing coordinate, not an available loan or
//! lending offer. Zero midpoint residual is not proof of executable arbitrage.

use std::collections::HashSet;

use crate::{CryptoError, FinancingCurve, ForwardQuote, MarketStrip, OptionError, PriceObservation, QuoteInstrument, QuoteWindow, SpotQuote, checked};

#[derive(Debug, Clone, PartialEq)]
pub struct ForwardFitLine {
    pub observation: PriceObservation,
    pub time_to_expiry_years: f64,
    pub quote_discount: f64,
    pub implied_base_discount: f64,
    pub quote_zero_rate: f64,
    pub implied_base_zero_rate: f64,
    /// Continuous ACT/365F fraction, using the two midpoint prices.
    pub annualized_log_carry: f64,
    /// Price-ratio bounds: F_bid/S_ask and F_ask/S_bid. Costs are excluded.
    pub annualized_log_carry_bid: f64,
    pub annualized_log_carry_ask: f64,
    pub reconstructed_forward: f64,
    pub midpoint_residual: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForwardCalibration {
    pub model_version: u32,
    pub calibration_id: String,
    pub window: QuoteWindow,
    pub spot_observation: PriceObservation,
    pub quote_anchor: FinancingCurve,
    pub markets: MarketStrip,
    /// Input maturity order, preserving IDs, versions, prices and timestamps.
    pub lines: Vec<ForwardFitLine>,
}

fn log_ratio(numerator: f64, denominator: f64) -> f64 {
    let relative = (numerator - denominator) / denominator;
    if relative.abs() < 0.5 { relative.ln_1p() } else { numerator.ln() - denominator.ln() }
}

/// All input quotes must pass the supplied clock policy. Quote maturities
/// increase strictly, with unique instrument IDs. No sorting, stale filtering,
/// stablecoin substitution, wing extrapolation or optimizer is implicit.
///
/// A supplied quote discount curve fixes the otherwise unidentified split of
/// quote financing and base yield. The report retains that full anchor.
pub fn fit_forward_snapshot(
    calibration_id: impl Into<String>,
    window: QuoteWindow,
    spot_observation: PriceObservation,
    observations: &[PriceObservation],
    quote_anchor: &FinancingCurve,
) -> Result<ForwardCalibration, OptionError> {
    let calibration_id = calibration_id.into();
    if calibration_id.is_empty() || calibration_id.len() > 256 || calibration_id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(OptionError::Invalid("calibration identity must be 1..=256 bytes without whitespace/control characters"));
    }
    if spot_observation.instrument() != QuoteInstrument::Spot || observations.is_empty() {
        return Err(OptionError::Invalid("forward calibration requires spot and at least one dated observation"));
    }
    window.validate(&spot_observation)?;
    let pair = spot_observation.pair();
    let now = window.as_of_unix_ms();
    if quote_anchor.currency() != pair.quote() || quote_anchor.as_of_unix_ms() != now {
        return Err(OptionError::Invalid("quote anchor currency and as-of must match the snapshot"));
    }
    let spot = SpotQuote::new(pair.clone(), spot_observation.prices().mid(), now)?;
    let mut ids = HashSet::new();
    ids.insert(spot_observation.instrument_id());
    let mut previous_expiry = now;
    let mut quotes = Vec::with_capacity(observations.len());
    for observation in observations {
        window.validate(observation)?;
        if observation.pair() != pair {
            return Err(CryptoError::PairMismatch { expected: pair.clone(), actual: observation.pair().clone() }.into());
        }
        let expiry = observation.instrument().expiry_unix_ms().ok_or(OptionError::Invalid("dated quote required after spot"))?;
        if expiry <= previous_expiry || !ids.insert(observation.instrument_id()) {
            return Err(OptionError::Invalid("forward observations need increasing expiries and unique IDs"));
        }
        quotes.push(ForwardQuote { expiry_unix_ms: expiry, forward: observation.prices().mid(), quote_discount: quote_anchor.discount(now, expiry)? });
        previous_expiry = expiry;
    }
    let markets = MarketStrip::new(spot, quotes)?;
    let mut lines = Vec::with_capacity(observations.len());
    for observation in observations {
        let expiry = observation.instrument().expiry_unix_ms().ok_or(OptionError::Invalid("dated quote required"))?;
        let market = markets.market(expiry)?;
        let time = market.time_to_expiry_years();
        let prices = observation.prices();
        let spot_prices = spot_observation.prices();
        let reconstructed = market.forward();
        let residual = checked("forward fit residual", reconstructed - prices.mid())?;
        if residual.abs() > 64.0 * f64::EPSILON * prices.mid().max(reconstructed) {
            return Err(OptionError::Invalid("forward reconstruction exceeds numerical tolerance"));
        }
        lines.push(ForwardFitLine {
            observation: observation.clone(),
            time_to_expiry_years: time,
            quote_discount: market.carry().quote_discount(),
            implied_base_discount: market.carry().base_discount(),
            quote_zero_rate: checked("quote zero rate", -market.carry().quote_discount().ln() / time)?,
            implied_base_zero_rate: checked("implied base zero rate", -market.carry().base_discount().ln() / time)?,
            annualized_log_carry: checked("midpoint log carry", log_ratio(prices.mid(), spot_prices.mid()) / time)?,
            annualized_log_carry_bid: checked("bid log carry", log_ratio(prices.bid(), spot_prices.ask()) / time)?,
            annualized_log_carry_ask: checked("ask log carry", log_ratio(prices.ask(), spot_prices.bid()) / time)?,
            reconstructed_forward: reconstructed,
            midpoint_residual: residual,
        });
    }
    Ok(ForwardCalibration { model_version: 1, calibration_id, window, spot_observation, quote_anchor: quote_anchor.clone(), markets, lines })
}

//! Refit one observed spot/forward bid-ask quote at a time, with the quote
//! discount anchor and annualized option IV fixed. These are input-quote
//! derivatives, distinct from the existing frozen-carry spot Greeks.

use crate::{BidAsk, EuropeanOption, ForwardCalibration, OptionError, OptionValuation, PriceObservation, checked, fit_forward_snapshot, positive};

#[derive(Debug, Clone, PartialEq)]
pub struct ForwardQuoteSensitivity {
    /// Original evidence; prices are quote currency per base unit.
    pub observation: PriceObservation,
    pub down_mid: f64,
    pub up_mid: f64,
    pub down: OptionValuation,
    pub up: OptionValuation,
    /// Quote PV per +1 absolute unit of this observation's midpoint.
    pub quote_delta: f64,
    /// Quote PV per squared absolute unit of this midpoint.
    pub quote_gamma: f64,
    /// Native settlement PV derivatives, with the same price coordinate.
    pub settlement_delta: f64,
    pub settlement_gamma: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForwardQuoteRisk {
    pub model_version: u32,
    pub calibration: ForwardCalibration,
    pub option: EuropeanOption,
    pub relative_bump: f64,
    pub base: OptionValuation,
    /// Spot first, then dated inputs in their original maturity order.
    pub factors: Vec<ForwardQuoteSensitivity>,
}

fn scaled(observation: &PriceObservation, multiplier: f64) -> Result<PriceObservation, OptionError> {
    let prices = observation.prices();
    Ok(PriceObservation::new(
        observation.instrument_id(),
        observation.specification_version(),
        observation.pair().clone(),
        observation.instrument(),
        BidAsk::new(checked("bumped bid", prices.bid() * multiplier)?, checked("bumped ask", prices.ask() * multiplier)?)?,
        observation.source_id(),
        observation.times(),
    )?)
}

fn derivatives(base: f64, down: f64, up: f64, left: f64, right: f64) -> Result<(f64, f64), OptionError> {
    let span = positive("quote bump span", left + right)?;
    let backward = checked("backward quote slope", (base - down) / left)?;
    let forward = checked("forward quote slope", (up - base) / right)?;
    Ok((
        checked("quote-input first derivative", (right / span) * backward + (left / span) * forward)?,
        checked("quote-input second derivative", 2.0 * ((forward - backward) / span))?,
    ))
}

/// Conditional, same-time sensitivities of one European option to each input
/// midpoint. Both sides of the selected bid-ask quote scale by 1 +/- bump;
/// other observations, quote discount factors, IV and quantities stay fixed.
///
/// The base calibration is rebuilt from retained observations and compared
/// with the supplied public report before pricing. No stale inputs are
/// refreshed, no maturity extrapolation or one-sided fallback is performed.
/// The whole report succeeds or returns an error. This allocates and refits
/// for every bucket; it is an analytics operation, not an order-path check.
pub fn forward_quote_risk(
    calibration: &ForwardCalibration,
    option: &EuropeanOption,
    volatility: f64,
    signed_contracts: f64,
    relative_bump: f64,
) -> Result<ForwardQuoteRisk, OptionError> {
    positive("relative quote bump", relative_bump)?;
    if relative_bump >= 1.0 {
        return Err(OptionError::Invalid("relative quote bump must be below one"));
    }
    let observations: Vec<_> = calibration.lines.iter().map(|line| line.observation.clone()).collect();
    let rebuild =
        |spot, dated: &[PriceObservation]| fit_forward_snapshot(calibration.calibration_id.clone(), calibration.window, spot, dated, &calibration.quote_anchor);
    let reconstructed = rebuild(calibration.spot_observation.clone(), &observations)?;
    if reconstructed != *calibration {
        return Err(OptionError::Invalid("calibration differs from its retained inputs"));
    }
    let value = |snapshot: &ForwardCalibration| snapshot.markets.market(option.expiry_unix_ms())?.value(option, volatility, signed_contracts);
    let base = value(&reconstructed)?;
    let mut factors = Vec::with_capacity(observations.len() + 1);
    for index in 0..=observations.len() {
        let observation = if index == 0 { &calibration.spot_observation } else { &observations[index - 1] };
        let lower = scaled(observation, 1.0 - relative_bump)?;
        let upper = scaled(observation, 1.0 + relative_bump)?;
        let down_mid = lower.prices().mid();
        let up_mid = upper.prices().mid();
        let left = positive("downward midpoint step", observation.prices().mid() - down_mid)?;
        let right = positive("upward midpoint step", up_mid - observation.prices().mid())?;
        let bumped_value = |replacement: PriceObservation| {
            let mut spot = calibration.spot_observation.clone();
            let mut dated = observations.clone();
            if index == 0 {
                spot = replacement;
            } else {
                dated[index - 1] = replacement;
            }
            value(&rebuild(spot, &dated)?)
        };
        let down = bumped_value(lower)?;
        let up = bumped_value(upper)?;
        let (quote_delta, quote_gamma) = derivatives(base.quote_value.amount(), down.quote_value.amount(), up.quote_value.amount(), left, right)?;
        let (settlement_delta, settlement_gamma) =
            derivatives(base.settlement_value.amount(), down.settlement_value.amount(), up.settlement_value.amount(), left, right)?;
        factors.push(ForwardQuoteSensitivity {
            observation: observation.clone(),
            down_mid,
            up_mid,
            down,
            up,
            quote_delta,
            quote_gamma,
            settlement_delta,
            settlement_gamma,
        });
    }
    Ok(ForwardQuoteRisk { model_version: 1, calibration: reconstructed, option: option.clone(), relative_bump, base, factors })
}

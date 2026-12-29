//! Joint same-time market-input scenarios, with a single refit shared by all
//! option legs. Native amounts remain grouped by currency; total quote PV is
//! an alternative valuation of the same legs, not an additional asset balance.

use std::collections::{BTreeMap, HashSet};

use crate::{
    Asset, AssetPair, BidAsk, FinancingCurve, ForwardCalibration, Money, OptionError, OptionPosition, OptionValuation, PriceObservation, checked, finite,
    fit_forward_snapshot, positive,
};

#[derive(Debug, Clone, PartialEq)]
pub struct InputScenario {
    name: String,
    spot_multiplier: f64,
    forward_multipliers: Vec<f64>,
    quote_rate_shifts: Vec<f64>,
    volatility_shift: f64,
}

impl InputScenario {
    /// Forward multipliers follow calibration.lines; rate shifts follow the
    /// original quote-anchor nodes. Lengths must match exactly at application.
    /// Rate shifts use that anchor's Simple/Continuous annual zero convention.
    /// Volatility shift is absolute annualized IV: 0.01 = one volatility point.
    pub fn new(
        name: impl Into<String>,
        spot_multiplier: f64,
        forward_multipliers: Vec<f64>,
        quote_rate_shifts: Vec<f64>,
        volatility_shift: f64,
    ) -> Result<Self, OptionError> {
        let name = name.into();
        if name.is_empty() || name.len() > 128 || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(OptionError::Invalid("input scenario name must be 1..=128 bytes without whitespace/control characters"));
        }
        positive("input scenario spot multiplier", spot_multiplier)?;
        for multiplier in &forward_multipliers {
            positive("input scenario forward multiplier", *multiplier)?;
        }
        for shift in &quote_rate_shifts {
            finite("input scenario zero-rate shift", *shift)?;
        }
        finite("input scenario volatility shift", volatility_shift)?;
        Ok(Self { name, spot_multiplier, forward_multipliers, quote_rate_shifts, volatility_shift })
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn spot_multiplier(&self) -> f64 {
        self.spot_multiplier
    }
    pub fn forward_multipliers(&self) -> &[f64] {
        &self.forward_multipliers
    }
    pub fn quote_rate_shifts(&self) -> &[f64] {
        &self.quote_rate_shifts
    }
    pub fn volatility_shift(&self) -> f64 {
        self.volatility_shift
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputBookValue {
    pub as_of_unix_ms: u64,
    pub pair: AssetPair,
    pub quote_value: Money,
    /// Sorted by asset code. These are native PV totals, not posted balances.
    pub settlement_values: Vec<Money>,
    /// Input position order; the contained Greeks retain frozen-carry meaning.
    pub legs: Vec<OptionValuation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputScenarioResult {
    pub scenario: InputScenario,
    /// Synthetic observations retain original IDs, versions and timestamps.
    pub calibration: ForwardCalibration,
    pub shocked: InputBookValue,
    pub quote_pnl: Money,
    /// Differences of like-currency native PV totals, without FX conversion.
    pub settlement_pnl: Vec<Money>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputScenarioReport {
    pub model_version: u32,
    pub calibration: ForwardCalibration,
    pub positions: Vec<OptionPosition>,
    pub base: InputBookValue,
    /// Caller order; all scenarios start from the same original snapshot.
    pub scenarios: Vec<InputScenarioResult>,
}

fn scale(observation: &PriceObservation, multiplier: f64) -> Result<PriceObservation, OptionError> {
    let prices = observation.prices();
    let shifted = BidAsk::new(checked("scenario bid", prices.bid() * multiplier)?, checked("scenario ask", prices.ask() * multiplier)?)?;
    // Exact representation checks distinguish lost moves from small moves.
    if multiplier.to_bits() != 1.0_f64.to_bits() && shifted.mid().to_bits() == prices.mid().to_bits() {
        return Err(OptionError::Invalid("scenario price move rounded away"));
    }
    Ok(PriceObservation::new(
        observation.instrument_id(),
        observation.specification_version(),
        observation.pair().clone(),
        observation.instrument(),
        shifted,
        observation.source_id(),
        observation.times(),
    )?)
}

pub(crate) fn refit(calibration: &ForwardCalibration, scenario: &InputScenario) -> Result<ForwardCalibration, OptionError> {
    let anchor = &calibration.quote_anchor;
    if scenario.forward_multipliers.len() != calibration.lines.len() || scenario.quote_rate_shifts.len() != anchor.nodes().len() {
        return Err(OptionError::Invalid("input scenario vectors must match forward quotes and anchor nodes exactly"));
    }
    let mut nodes = anchor.nodes().to_vec();
    for (node, shift) in nodes.iter_mut().zip(&scenario.quote_rate_shifts) {
        let old = node.annual_rate;
        node.annual_rate = checked("scenario zero rate", old + shift)?;
        if *shift != 0.0 && node.annual_rate.to_bits() == old.to_bits() {
            return Err(OptionError::Invalid("scenario zero-rate move rounded away"));
        }
    }
    let curve = FinancingCurve::new(anchor.curve_id(), anchor.currency().clone(), anchor.as_of_unix_ms(), anchor.convention(), nodes)?;
    let dated = calibration
        .lines
        .iter()
        .zip(&scenario.forward_multipliers)
        .map(|(line, multiplier)| scale(&line.observation, *multiplier))
        .collect::<Result<Vec<_>, _>>()?;
    fit_forward_snapshot(
        calibration.calibration_id.clone(),
        calibration.window,
        scale(&calibration.spot_observation, scenario.spot_multiplier)?,
        &dated,
        &curve,
    )
}

fn value_book(calibration: &ForwardCalibration, positions: &[OptionPosition], shift: f64) -> Result<InputBookValue, OptionError> {
    let pair = calibration.spot_observation.pair().clone();
    let mut total = 0.0;
    let mut native: BTreeMap<Asset, f64> = BTreeMap::new();
    let mut legs = Vec::with_capacity(positions.len());
    for position in positions {
        let volatility = checked("scenario option volatility", position.volatility() + shift)?;
        if shift != 0.0 && volatility.to_bits() == position.volatility().to_bits() {
            return Err(OptionError::Invalid("scenario volatility move rounded away"));
        }
        let option = position.option();
        let value = calibration.markets.market(option.expiry_unix_ms())?.value(option, volatility, position.signed_contracts())?;
        total = checked("input book quote PV", total + value.quote_value.amount())?;
        let amount = native.entry(value.settlement_value.currency().clone()).or_default();
        *amount = checked("input book native PV", *amount + value.settlement_value.amount())?;
        legs.push(value);
    }
    let settlement_values = native.into_iter().map(|(currency, amount)| Money::new(amount, currency)).collect::<Result<Vec<_>, _>>()?;
    Ok(InputBookValue {
        as_of_unix_ms: calibration.window.as_of_unix_ms(),
        quote_value: Money::new(total, pair.quote().clone())?,
        pair,
        settlement_values,
        legs,
    })
}

/// Rebuild and verify the public calibration, then fully revalue each joint
/// scenario from that original snapshot. Position IVs are explicit and receive
/// one common absolute shift; no smile is refitted. As-of, expiries and signed
/// quantities stay fixed. All legs must share the calibration's asset pair.
/// Any invalid curve, leg or scenario returns an error for the whole report.
pub fn run_input_scenarios(
    calibration: &ForwardCalibration,
    positions: &[OptionPosition],
    scenarios: &[InputScenario],
) -> Result<InputScenarioReport, OptionError> {
    let dated: Vec<_> = calibration.lines.iter().map(|line| line.observation.clone()).collect();
    let rebuilt =
        fit_forward_snapshot(calibration.calibration_id.clone(), calibration.window, calibration.spot_observation.clone(), &dated, &calibration.quote_anchor)?;
    if rebuilt != *calibration {
        return Err(OptionError::Invalid("calibration differs from its retained inputs"));
    }
    let mut names = HashSet::new();
    if scenarios.iter().any(|scenario| !names.insert(scenario.name())) {
        return Err(OptionError::Invalid("input scenario names must be unique"));
    }
    let base = value_book(&rebuilt, positions, 0.0)?;
    let mut results = Vec::with_capacity(scenarios.len());
    for scenario in scenarios {
        let synthetic = refit(&rebuilt, scenario)?;
        let shocked = value_book(&synthetic, positions, scenario.volatility_shift)?;
        let quote_pnl =
            Money::new(checked("input scenario quote P&L", shocked.quote_value.amount() - base.quote_value.amount())?, base.quote_value.currency().clone())?;
        let settlement_pnl = shocked
            .settlement_values
            .iter()
            .zip(&base.settlement_values)
            .map(|(new, old)| Money::new(checked("input scenario native P&L", new.amount() - old.amount())?, old.currency().clone()))
            .collect::<Result<Vec<_>, _>>()?;
        results.push(InputScenarioResult { scenario: scenario.clone(), calibration: synthetic, shocked, quote_pnl, settlement_pnl });
    }
    Ok(InputScenarioReport { model_version: 1, calibration: rebuilt, positions: positions.to_vec(), base, scenarios: results })
}

//! Quote-anchor zero-rate buckets with observed spot/forward prices and IV
//! fixed. Refit implied base factors after every anchor-rate change. This
//! is distinct from the existing rate shocks that hold base carry fixed.

use crate::{EuropeanOption, FinancingCurve, ForwardCalibration, Money, OptionError, OptionValuation, RateNode, checked, fit_forward_snapshot, positive};

#[derive(Debug, Clone, PartialEq)]
pub struct AnchorRateScenario {
    /// Synthetic rates in the original anchor's convention and maturity order.
    pub nodes: Vec<RateNode>,
    pub valuation: OptionValuation,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnchorRateBucket {
    pub node_index: usize,
    pub node: RateNode,
    pub down_rate: f64,
    pub up_rate: f64,
    pub down: OptionValuation,
    pub up: OptionValuation,
    /// Quote PV derivatives per +1.0 annual fractional zero rate and its square.
    pub quote_delta: f64,
    pub quote_gamma: f64,
    /// Signed linear estimate for +1 bp: quote_delta * 0.0001.
    pub quote_pv01: Money,
    pub settlement_delta: f64,
    pub settlement_gamma: f64,
    pub settlement_pv01: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuoteAnchorRisk {
    pub model_version: u32,
    pub calibration: ForwardCalibration,
    pub option: EuropeanOption,
    /// Absolute annual rate fraction; 0.0001 is one basis point.
    pub rate_bump: f64,
    pub base: OptionValuation,
    pub buckets: Vec<AnchorRateBucket>,
    /// Full parallel revaluations; own bucket gammas do not sum to parallel gamma.
    pub parallel_down: AnchorRateScenario,
    pub parallel_up: AnchorRateScenario,
}

fn shifted(nodes: &[RateNode], selected: Option<usize>, shift: f64) -> Result<Vec<RateNode>, OptionError> {
    let mut result = nodes.to_vec();
    for (index, node) in result.iter_mut().enumerate() {
        if selected.is_none() || selected == Some(index) {
            let old = node.annual_rate;
            node.annual_rate = checked("bumped anchor zero rate", old + shift)?;
            positive("represented anchor rate step", (node.annual_rate - old).abs())?;
        }
    }
    Ok(result)
}

fn refit(calibration: &ForwardCalibration, curve: &FinancingCurve) -> Result<ForwardCalibration, OptionError> {
    let observations: Vec<_> = calibration.lines.iter().map(|line| line.observation.clone()).collect();
    fit_forward_snapshot(calibration.calibration_id.clone(), calibration.window, calibration.spot_observation.clone(), &observations, curve)
}

fn derivatives(base: f64, down: f64, up: f64, left: f64, right: f64) -> Result<(f64, f64), OptionError> {
    let span = positive("anchor rate step span", left + right)?;
    let backward = checked("backward anchor slope", (base - down) / left)?;
    let forward = checked("forward anchor slope", (up - base) / right)?;
    Ok((
        checked("anchor first derivative", (right / span) * backward + (left / span) * forward)?,
        checked("anchor second derivative", 2.0 * ((forward - backward) / span))?,
    ))
}

/// Reprice one European option after zero-rate node bumps and a parallel shift.
/// Both directions use the original Simple or Continuous curve convention.
/// Prices, original timestamps, option IV, expiry and quantity remain fixed.
///
/// Anchor DFs are sampled at forward-quote maturities by the existing fit;
/// option DFs then follow MarketStrip interpolation. This does not substitute
/// a direct anchor DF at option expiry. Every curve and value must be valid;
/// the whole report succeeds or returns an error, without one-sided fallback.
pub fn quote_anchor_risk(
    calibration: &ForwardCalibration,
    option: &EuropeanOption,
    volatility: f64,
    signed_contracts: f64,
    rate_bump: f64,
) -> Result<QuoteAnchorRisk, OptionError> {
    positive("anchor rate bump", rate_bump)?;
    let original = &calibration.quote_anchor;
    let rebuilt = refit(calibration, original)?;
    if rebuilt != *calibration {
        return Err(OptionError::Invalid("calibration differs from its retained inputs"));
    }
    let base = rebuilt.markets.market(option.expiry_unix_ms())?.value(option, volatility, signed_contracts)?;
    let value_nodes = |nodes: Vec<RateNode>| -> Result<AnchorRateScenario, OptionError> {
        let curve = FinancingCurve::new(original.curve_id(), original.currency().clone(), original.as_of_unix_ms(), original.convention(), nodes.clone())?;
        let valuation = refit(calibration, &curve)?.markets.market(option.expiry_unix_ms())?.value(option, volatility, signed_contracts)?;
        Ok(AnchorRateScenario { nodes, valuation })
    };
    let mut buckets = Vec::with_capacity(original.nodes().len());
    for (index, node) in original.nodes().iter().enumerate() {
        let down = value_nodes(shifted(original.nodes(), Some(index), -rate_bump)?)?;
        let up = value_nodes(shifted(original.nodes(), Some(index), rate_bump)?)?;
        let down_rate = down.nodes[index].annual_rate;
        let up_rate = up.nodes[index].annual_rate;
        let left = positive("downward anchor rate step", node.annual_rate - down_rate)?;
        let right = positive("upward anchor rate step", up_rate - node.annual_rate)?;
        let (quote_delta, quote_gamma) =
            derivatives(base.quote_value.amount(), down.valuation.quote_value.amount(), up.valuation.quote_value.amount(), left, right)?;
        let (settlement_delta, settlement_gamma) =
            derivatives(base.settlement_value.amount(), down.valuation.settlement_value.amount(), up.valuation.settlement_value.amount(), left, right)?;
        buckets.push(AnchorRateBucket {
            node_index: index,
            node: *node,
            down_rate,
            up_rate,
            down: down.valuation,
            up: up.valuation,
            quote_delta,
            quote_gamma,
            quote_pv01: Money::new(checked("quote PV01", quote_delta * 0.0001)?, base.quote_value.currency().clone())?,
            settlement_delta,
            settlement_gamma,
            settlement_pv01: Money::new(checked("settlement PV01", settlement_delta * 0.0001)?, base.settlement_value.currency().clone())?,
        });
    }
    let parallel_down = value_nodes(shifted(original.nodes(), None, -rate_bump)?)?;
    let parallel_up = value_nodes(shifted(original.nodes(), None, rate_bump)?)?;
    Ok(QuoteAnchorRisk { model_version: 1, calibration: rebuilt, option: option.clone(), rate_bump, base, buckets, parallel_down, parallel_up })
}

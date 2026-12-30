//! Joint same-time raw market shocks and full surface revaluation.
use crate::option_quote_risk::{change, shifted_chain};
use crate::*;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceMove {
    SpotMultiplier(f64),
    /// Absolute midpoint change in quote per base, scaling both sides proportionally.
    SpotShift(Money),
    Forward {
        instrument_id: String,
        specification_version: u64,
        multiplier: f64,
    },
    /// Additive annual rate in the retained anchor convention.
    QuoteRate {
        maturity_unix_ms: u64,
        shift: f64,
    },
    /// Signed quote per base, converted into the feed unit at scenario spot.
    Premium {
        instrument_id: String,
        specification_version: u64,
        shift: Money,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceLegPnl {
    pub quote_pnl: Money,
    pub settlement_pnl: Money,
    pub native_change_in_quote: Money,
    pub retranslation: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceAttribution {
    /// Each input repriced alone against the same base, in request order.
    pub standalone: Vec<Money>,
    /// Joint quote change less the sum of standalone changes.
    pub interaction: Money,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("cannot isolate surface move {index}: {source}")]
pub struct IsolatedMoveError {
    pub index: usize,
    #[source]
    pub source: SurfaceFitError,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceScenario {
    pub model_version: u32,
    pub fit: SurfaceFit,
    pub positions: Vec<SurfacePosition>,
    pub moves: Vec<SurfaceMove>,
    pub base: SurfaceBookValue,
    pub shocked_fit: SurfaceFit,
    pub shocked: SurfaceBookValue,
    pub quote_pnl: Money,
    pub legs: Vec<SurfaceLegPnl>,
    /// A valid joint shock can have an inadmissible isolated component.
    pub attribution: Result<SurfaceAttribution, IsolatedMoveError>,
}

fn chains(fit: &SurfaceFit, moves: &[SurfaceMove]) -> Result<Vec<OptionChain>, OptionError> {
    let cal = &fit.rows()[0].smile.chain().calibration;
    let spot = cal.markets.spot();
    let amount = |x: &Money| if x.currency() == spot.pair().quote() { Ok(x.amount()) } else { Err(OptionError::Invalid("expected quote currency")) };
    let mut s = None;
    let mut absolute = None;
    let mut f = vec![1.0; cal.lines.len()];
    let nodes = cal.quote_anchor.nodes();
    let mut rates = vec![0.0; nodes.len()];
    let mut used = HashSet::new();
    let mut premiums = HashMap::new();
    let duplicate = OptionError::Invalid("duplicate surface move");
    for m in moves {
        match m {
            SurfaceMove::SpotMultiplier(k) => {
                if s.replace(*k).is_some() {
                    return Err(duplicate);
                }
            }
            SurfaceMove::SpotShift(x) => {
                let h = amount(x)?;
                let k = positive("shifted spot", spot.price() + h)? / spot.price();
                absolute = Some(h);
                if s.replace(k).is_some() {
                    return Err(duplicate);
                }
            }
            SurfaceMove::Forward { instrument_id, specification_version, multiplier } => {
                let i = cal
                    .lines
                    .iter()
                    .position(|l| l.observation.instrument_id() == instrument_id && l.observation.specification_version() == *specification_version)
                    .ok_or(OptionError::Invalid("unknown dated observation or version"))?;
                if !used.insert((0, i)) {
                    return Err(duplicate);
                }
                f[i] = *multiplier;
            }
            SurfaceMove::QuoteRate { maturity_unix_ms, shift } => {
                let i = nodes.iter().position(|n| n.maturity_unix_ms == *maturity_unix_ms).ok_or(OptionError::Invalid("unknown quote rate node"))?;
                if !used.insert((1, i)) {
                    return Err(duplicate);
                }
                rates[i] = *shift;
            }
            SurfaceMove::Premium { instrument_id, specification_version, shift } => {
                if premiums.insert((instrument_id.as_str(), *specification_version), amount(shift)?).is_some() {
                    return Err(duplicate);
                }
            }
        }
    }
    let scenario = InputScenario::new("surface", s.unwrap_or(1.0), f, rates, 0.0)?;
    let new = input_scenario::refit(cal, &scenario)?;
    if let Some(h) = absolute {
        if (new.markets.spot().price() - spot.price() - h).abs() > 1e-8 * h.abs() {
            return Err(OptionError::Invalid("spot move lost precision"));
        }
    }
    let mut out = Vec::new();
    for r in fit.rows() {
        let c = r.smile.chain();
        let shifts: Vec<_> = c.rows.iter().map(|x| premiums.remove(&(x.option.instrument_id(), x.option.specification_version())).unwrap_or(0.0)).collect();
        out.push(shifted_chain(c, &new, &shifts)?);
    }
    if !premiums.is_empty() {
        return Err(OptionError::Invalid("unknown option premium or version"));
    }
    Ok(out)
}

fn reprice(fit: &SurfaceFit, p: &[SurfacePosition], moves: &[SurfaceMove]) -> Result<(SurfaceFit, SurfaceBookValue), SurfaceFitError> {
    let new = refit(fit, moves)?;
    let book = value_option_book(new.surface(), p)?;
    Ok((new, book))
}

pub(crate) fn refit(fit: &SurfaceFit, moves: &[SurfaceMove]) -> Result<SurfaceFit, SurfaceFitError> {
    let rebuilt = chains(fit, moves)?;
    let inputs: Vec<_> =
        fit.rows().iter().zip(&rebuilt).map(|(r, chain)| SurfaceInput { chain, basis: r.smile.basis(), left: r.left, right: r.right }).collect();
    fit_option_surface(&inputs, fit.surface().moneyness(), fit.mode())
}

pub(crate) fn pnl(a: &OptionValuation, b: &OptionValuation, s0: f64, s1: f64) -> Result<SurfaceLegPnl, OptionError> {
    let quote_pnl = change(&a.quote_value, &b.quote_value)?;
    let settlement_pnl = change(&a.settlement_value, &b.settlement_value)?;
    let q = quote_pnl.currency();
    let (from, to) = if settlement_pnl.currency() == q { (1.0, 1.0) } else { (s0, s1) };
    let native_change_in_quote = Money::new(settlement_pnl.amount() * to, q.clone())?;
    let retranslation = Money::new(a.settlement_value.amount() * (to - from), q.clone())?;
    Ok(SurfaceLegPnl { quote_pnl, settlement_pnl, native_change_in_quote, retranslation })
}

fn attribute(fit: &SurfaceFit, p: &[SurfacePosition], moves: &[SurfaceMove], base: &Money, total: &Money) -> Result<SurfaceAttribution, IsolatedMoveError> {
    let mut standalone = Vec::new();
    let mut interaction = total.clone();
    for (index, m) in moves.iter().enumerate() {
        let isolate = || -> Result<_, SurfaceFitError> {
            let delta = if moves.len() == 1 {
                total.clone()
            } else {
                let (_, v) = reprice(fit, p, std::slice::from_ref(m))?;
                change(base, &v.quote_value)?
            };
            Ok((change(&delta, &interaction)?, delta))
        };
        let (rest, delta) = isolate().map_err(|source| IsolatedMoveError { index, source })?;
        interaction = rest;
        standalone.push(delta);
    }
    Ok(SurfaceAttribution { standalone, interaction })
}

/// Refit spot, forwards, financing and all option chains simultaneously.
/// Preserve the K/F grid, policies, evidence times and signed positions.
/// Inspect attribution separately before using any interaction estimate.
pub fn run_surface_scenario(fit: &SurfaceFit, positions: &[SurfacePosition], moves: &[SurfaceMove]) -> Result<SurfaceScenario, SurfaceFitError> {
    if positions.is_empty() || moves.is_empty() {
        return Err(OptionError::Invalid("need positions and surface moves").into());
    }
    let base = value_option_book(fit.surface(), positions)?;
    let (shocked_fit, shocked) = reprice(fit, positions, moves)?;
    let quote_pnl = change(&base.quote_value, &shocked.quote_value)?;
    let s0 = fit.surface().markets().spot().price();
    let s1 = shocked_fit.surface().markets().spot().price();
    let legs = base.legs.iter().zip(&shocked.legs).map(|(a, b)| pnl(a, b, s0, s1)).collect::<Result<_, _>>()?;
    let attribution = attribute(fit, positions, moves, &base.quote_value, &quote_pnl);
    Ok(SurfaceScenario {
        model_version: 1,
        fit: fit.clone(),
        positions: positions.to_vec(),
        moves: moves.to_vec(),
        base,
        shocked_fit,
        shocked,
        quote_pnl,
        legs,
        attribution,
    })
}

//! Two-sided premium shifts with full smile and surface recalibration.
use crate::option_chain::per_base;
use crate::*;
use std::collections::HashSet;

/// Absolute positive bid and ask shift, in quote currency per base unit.
#[derive(Debug, Clone, PartialEq)]
pub struct PremiumBump {
    pub instrument_id: String,
    pub specification_version: u64,
    pub quote_per_base: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PremiumDirection {
    Down,
    Up,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PremiumRiskError {
    #[error(transparent)]
    Input(#[from] OptionError),
    #[error("{instrument_id} {direction:?} premium shock failed: {source}")]
    Shock {
        instrument_id: String,
        direction: PremiumDirection,
        #[source]
        source: SurfaceFitError,
    },
}

/// Compact diagnostics for one refitted expiry.
#[derive(Debug, Clone, PartialEq)]
pub struct PremiumFit {
    pub expiry_unix_ms: u64,
    pub weights: [f64; 3],
    pub scaled_rms: f64,
    pub spread_misses: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PremiumShock {
    /// Synthetic quote in the original feed units.
    pub observation: OptionQuote,
    pub fits: Vec<PremiumFit>,
    pub book: SurfaceBookValue,
    pub quote_pnl: Money,
    /// Both vectors follow position order and describe the same economic change.
    pub leg_quote_pnl: Vec<Money>,
    pub leg_settlement_pnl: Vec<Money>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PremiumBucket {
    pub bump: PremiumBump,
    pub down: PremiumShock,
    pub up: PremiumShock,
    /// Central differences of quote PV with respect to quote premium per base.
    pub quote_slope: f64,
    pub quote_curvature: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PremiumRisk {
    pub model_version: u32,
    pub fit: SurfaceFit,
    pub positions: Vec<SurfacePosition>,
    pub base: SurfaceBookValue,
    pub buckets: Vec<PremiumBucket>,
}

fn shift(chain: &OptionChain, index: usize, h: f64) -> Result<OptionChain, OptionError> {
    let mut shifts = vec![0.0; chain.rows.len()];
    shifts[index] = h;
    shifted_chain(chain, &chain.calibration, &shifts)
}

pub(crate) fn shifted_chain(chain: &OptionChain, cal: &ForwardCalibration, shifts: &[f64]) -> Result<OptionChain, OptionError> {
    if shifts.len() != chain.rows.len() {
        return Err(OptionError::Invalid("premium shift count"));
    }
    let spot = cal.markets.spot().price();
    let mut quotes: Vec<_> = chain.rows.iter().map(|r| (r.option.clone(), r.observation.clone())).collect();
    for ((o, q), &h) in quotes.iter_mut().zip(shifts) {
        if h == 0.0 {
            continue;
        }
        let units = match q.unit {
            PremiumUnit::PerContract => o.base_units_per_contract(),
            PremiumUnit::PerBaseUnit => 1.0,
        };
        let fx = if q.bid.currency() == o.pair().base() { spot } else { 1.0 };
        let raw = checked("feed premium shift", h * units / fx)?;
        let move_price = |p: &Money| -> Result<Money, OptionError> {
            let x = p.amount() + raw;
            if x.to_bits() == p.amount().to_bits() {
                return Err(OptionError::Invalid("feed move rounded away"));
            }
            Ok(Money::new(x, p.currency().clone())?)
        };
        q.bid = move_price(&q.bid)?;
        q.ask = move_price(&q.ask)?;
    }
    let new = calibrate_option_chain(cal, &quotes, chain.zero_bid, chain.max_volatility)?;
    // Sorting is by strike and kind, independent of price.
    for ((a, b), &h) in chain.rows.iter().zip(&new.rows).zip(shifts) {
        if h == 0.0 {
            continue;
        }
        let fx = if a.observation.bid.currency() == a.option.pair().base() { positive("premium FX ratio", spot / chain.market.spot().price())? } else { 1.0 };
        for (before, after) in [(a.bid, b.bid), (a.mid, b.mid), (a.ask, b.ask)] {
            let delta = per_base(b, after)? - checked("rebased premium", per_base(a, before)? * fx)?;
            if (delta - h).abs() > 1e-8 * h.abs() {
                return Err(OptionError::Invalid("premium shift lost precision"));
            }
        }
    }
    Ok(new)
}

pub(crate) fn change(old: &Money, new: &Money) -> Result<Money, OptionError> {
    if old.currency() != new.currency() {
        return Err(OptionError::Invalid("PV currency changed"));
    }
    Ok(Money::new(new.amount() - old.amount(), old.currency().clone())?)
}

fn shock(fit: &SurfaceFit, positions: &[SurfacePosition], base: &SurfaceBookValue, i: usize, j: usize, h: f64) -> Result<PremiumShock, SurfaceFitError> {
    let shifted = shift(fit.rows()[i].smile.chain(), j, h)?;
    let inputs: Vec<_> = fit
        .rows()
        .iter()
        .enumerate()
        .map(|(k, r)| SurfaceInput { chain: if k == i { &shifted } else { r.smile.chain() }, basis: r.smile.basis(), left: r.left, right: r.right })
        .collect();
    let new = fit_option_surface(&inputs, fit.surface().moneyness(), fit.mode())?;
    let book = value_option_book(new.surface(), positions)?;
    let fits = new
        .rows()
        .iter()
        .map(|r| PremiumFit {
            expiry_unix_ms: r.smile.chain().market.carry().expiry_unix_ms(),
            weights: r.smile.weights(),
            scaled_rms: r.smile.scaled_rms(),
            spread_misses: r.smile.residuals().iter().filter(|x| x.outside > 0.0).count(),
        })
        .collect();
    let mut leg_quote_pnl = Vec::new();
    let mut leg_settlement_pnl = Vec::new();
    for (a, b) in base.legs.iter().zip(&book.legs) {
        leg_quote_pnl.push(change(&a.quote_value, &b.quote_value)?);
        leg_settlement_pnl.push(change(&a.settlement_value, &b.settlement_value)?);
    }
    let quote_pnl = change(&base.quote_value, &book.quote_value)?;
    Ok(PremiumShock { observation: shifted.rows[j].observation.clone(), fits, book, quote_pnl, leg_quote_pnl, leg_settlement_pnl })
}

/// Reprice every leg after each independent shift. The original spot, carry,
/// IV cap, basis, grid, weights policy and wing permissions stay fixed.
/// Either direction failing rejects the report. Book Greeks still freeze IV.
pub fn risk_option_premiums(fit: &SurfaceFit, positions: &[SurfacePosition], bumps: &[PremiumBump]) -> Result<PremiumRisk, PremiumRiskError> {
    if positions.is_empty() || bumps.is_empty() {
        return Err(OptionError::Invalid("need positions and premium bumps").into());
    }
    let base = value_option_book(fit.surface(), positions)?;
    let mut seen = HashSet::new();
    let mut buckets = Vec::new();
    for bump in bumps {
        let id = &bump.instrument_id;
        let h = bump.quote_per_base.amount();
        if h <= 0.0 || bump.quote_per_base.currency() != base.quote_value.currency() || !seen.insert(id) {
            return Err(OptionError::Invalid("need unique IDs and positive bumps in quote currency").into());
        }
        let (i, j) = fit
            .rows()
            .iter()
            .enumerate()
            .find_map(|(i, row)| {
                row.smile
                    .chain()
                    .rows
                    .iter()
                    .position(|r| r.option.instrument_id() == id && r.option.specification_version() == bump.specification_version)
                    .map(|j| (i, j))
            })
            .ok_or(OptionError::Invalid("unknown option premium ID or version"))?;
        let run = |direction, amount| {
            shock(fit, positions, &base, i, j, amount).map_err(|source| PremiumRiskError::Shock { instrument_id: id.clone(), direction, source })
        };
        let down = run(PremiumDirection::Down, -h)?;
        let up = run(PremiumDirection::Up, h)?;
        let (u, d) = (up.quote_pnl.amount(), down.quote_pnl.amount());
        let quote_slope = checked("premium slope", u.midpoint(-d) / h).map_err(OptionError::from)?;
        let quote_curvature = checked("premium curvature", (u + d) / h / h).map_err(OptionError::from)?;
        buckets.push(PremiumBucket { bump: bump.clone(), down, up, quote_slope, quote_curvature });
    }
    Ok(PremiumRisk { model_version: 1, fit: fit.clone(), positions: positions.to_vec(), base, buckets })
}

//! Leave-one-strike-out relative value in quote units per base.
use crate::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelativeClass {
    /// Every model price is below the observed bid.
    Rich,
    /// Every model price is above the observed ask.
    Cheap,
    /// Every model price is in the closed bid/ask interval.
    Inside,
    Mixed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RelativeBand {
    pub low: f64,
    pub high: f64,
    pub class: RelativeClass,
    /// Common signed distance outside the spread. Positive means cheap.
    pub edge: f64,
}

fn band(s: &SmileResidual, prices: &[f64]) -> RelativeBand {
    let mut low = s.fitted;
    let mut high = low;
    for &p in prices {
        low = low.min(p);
        high = high.max(p);
    }
    use RelativeClass::*;
    let (class, edge) = if high < s.bid {
        (Rich, high - s.bid)
    } else if low > s.ask {
        (Cheap, low - s.ask)
    } else if low >= s.bid && high <= s.ask {
        (Inside, 0.0)
    } else {
        (Mixed, 0.0)
    };
    RelativeBand { low, high, class, edge }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelativeMark {
    /// Includes fitted minus mid, scaled residual and one-contract native PV.
    pub score: StrikeScore,
    /// Fitted IV minus midpoint IV in decimal volatility.
    pub iv_error: f64,
    pub edge: f64,
}

fn mark(f: &SurfaceFit, o: &EuropeanOption, q: &OptionQuote) -> Result<RelativeMark, SurfaceFitError> {
    let score = score_unseen_strike(f, o, q)?;
    let IvOutcome::Solved { volatility, .. } = score.observation.mid.outcome else {
        return Err(OptionError::Invalid("unsolved target IV").into());
    };
    let iv_error = checked("held-out IV error", score.prediction.volatility - volatility).map_err(OptionError::from)?;
    let edge = band(&score.smooth, &[]).edge;
    Ok(RelativeMark { score, iv_error, edge })
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelativeShock {
    pub fixed: RelativeMark,
    pub reselected: RelativeMark,
    pub winner: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelativeView {
    pub base: RelativeMark,
    pub winner: usize,
    pub down: RelativeShock,
    pub up: RelativeShock,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelativeValue {
    pub bump: PremiumBump,
    pub per_expiry: RelativeView,
    pub shared: RelativeView,
    pub initial: RelativeBand,
    /// Includes both initial prices and all eight stressed prices.
    pub stressed: RelativeBand,
    pub absolute_iv_gap: f64,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RelativeError {
    #[error("{mode:?} base: {source}")]
    Base {
        mode: SurfaceWeights,
        #[source]
        source: SurfaceFitError,
    },
    #[error("{mode:?} {direction:?}: {source}")]
    Shock {
        mode: SurfaceWeights,
        direction: PremiumDirection,
        #[source]
        source: SurfaceFitError,
    },
    #[error("need positive premium step in target quote currency")]
    Step,
}

/// Supply training chains, forwards and menus independent of the omitted
/// strike. Perturb one retained premium. Both modes must pass every check.
pub fn strike_relative_value(
    inputs: &[SurfaceInput<'_>],
    grid: &[f64],
    menu: &[&[SmileBasis]],
    o: &EuropeanOption,
    q: &OptionQuote,
    bump: &PremiumBump,
) -> Result<RelativeValue, RelativeError> {
    let h = bump.quote_per_base.amount();
    if h <= 0.0 || bump.quote_per_base.currency() != o.pair().quote() {
        return Err(RelativeError::Step);
    }
    let view = |mode| -> Result<RelativeView, RelativeError> {
        let base_error = |source| RelativeError::Base { mode, source };
        let seed = fit_option_surface(inputs, grid, mode).map_err(base_error)?;
        let best = select_surface_basis(&seed, menu).map_err(base_error)?;
        let base = mark(&best.fit, o, q).map_err(base_error)?;
        let shock = |amount| -> Result<RelativeShock, SurfaceFitError> {
            let shift = Money::new(amount, o.pair().quote().clone()).map_err(OptionError::from)?;
            let m = SurfaceMove::Premium { instrument_id: bump.instrument_id.clone(), specification_version: bump.specification_version, shift };
            let fit = surface_scenario::refit(&best.fit, &[m])?;
            let fixed = mark(&fit, o, q)?;
            let s = surface_basis::search(&fit, &seed, menu)?;
            Ok(RelativeShock { fixed, reselected: mark(&s.fit, o, q)?, winner: s.winner })
        };
        let run = |direction, x| shock(x).map_err(|source| RelativeError::Shock { mode, direction, source });
        Ok(RelativeView { base, winner: best.winner, down: run(PremiumDirection::Down, -h)?, up: run(PremiumDirection::Up, h)? })
    };
    let per_expiry = view(SurfaceWeights::PerExpiry)?;
    let shared = view(SurfaceWeights::Shared)?;
    let a = &per_expiry.base.score;
    let b = &shared.base.score;
    let initial = band(&a.smooth, &[b.smooth.fitted]);
    let mut prices = vec![b.smooth.fitted];
    for v in [&per_expiry, &shared] {
        for s in [&v.down, &v.up] {
            prices.extend([s.fixed.score.smooth.fitted, s.reselected.score.smooth.fitted]);
        }
    }
    let stressed = band(&a.smooth, &prices);
    let absolute_iv_gap = (a.prediction.volatility - b.prediction.volatility).abs();
    Ok(RelativeValue { bump: bump.clone(), per_expiry, shared, initial, stressed, absolute_iv_gap })
}

//! Explicit finite basis search over a previously checked surface.
use crate::*;

#[derive(Debug, Clone, PartialEq)]
pub struct BasisTrial {
    /// One fixed basis per expiry, in the original order.
    pub bases: Vec<SmileBasis>,
    /// Sum of squared scaled errors over all quotes, or the failed check.
    pub scaled_sse: Result<f64, SurfaceFitError>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BasisSelection {
    pub fit: SurfaceFit,
    pub winner: usize,
    /// Trial zero uses the original seed bases on the current inputs.
    pub trials: Vec<BasisTrial>,
}

fn loss(f: &SurfaceFit) -> Result<f64, SurfaceFitError> {
    let s: f64 = f.rows().iter().flat_map(|r| r.smile.residuals()).map(|r| r.scaled_error.powi(2)).sum();
    if !s.is_finite() {
        return Err(OptionError::Invalid("nonfinite pooled loss").into());
    }
    Ok(s)
}

/// Each list adds choices for one expiry. Empty lists freeze that row.
/// Baseline first, earliest expiry varying fastest. First minimum wins.
/// The caller must keep every spread floor fixed. At most 4096 trials.
pub fn select_surface_basis(base: &SurfaceFit, extra: &[&[SmileBasis]]) -> Result<BasisSelection, SurfaceFitError> {
    loss(base)?;
    search(base, base, extra)
}

// Keep trial zero and tie order stable across shocks, even if trial zero fails.
pub(crate) fn search(base: &SurfaceFit, seed: &SurfaceFit, extra: &[&[SmileBasis]]) -> Result<BasisSelection, SurfaceFitError> {
    let rows = base.rows();
    if rows.len() != seed.rows().len() {
        return Err(OptionError::Invalid("seed row count").into());
    }
    if rows.len() != extra.len() {
        return Err(OptionError::Invalid("one menu per expiry").into());
    }
    let mut count = 1;
    for (r, menu) in rows.iter().zip(extra) {
        if menu.len() >= 4096 / count {
            return Err(OptionError::Invalid("basis search exceeds 4096 trials").into());
        }
        count *= menu.len() + 1;
        for &b in *menu {
            b.validate()?;
            if b.floor.to_bits() != r.smile.basis().floor.to_bits() {
                return Err(OptionError::Invalid("spread floor changed").into());
            }
        }
    }
    let mut inputs: Vec<_> = rows.iter().map(|r| SurfaceInput { chain: r.smile.chain(), basis: r.smile.basis(), left: r.left, right: r.right }).collect();
    let mut best = f64::INFINITY;
    let mut fit = base.clone();
    let mut winner = 0;
    let mut trials = Vec::with_capacity(count);
    for index in 0..count {
        let mut code = index;
        for ((input, r), menu) in inputs.iter_mut().zip(seed.rows()).zip(extra) {
            let slot = code % (menu.len() + 1);
            code /= menu.len() + 1;
            input.basis = if slot == 0 { r.smile.basis() } else { menu[slot - 1] };
        }
        let candidate = if inputs.iter().zip(rows).all(|(i, r)| i.basis == r.smile.basis()) {
            Ok(base.clone())
        } else {
            fit_option_surface(&inputs, base.surface().moneyness(), base.mode())
        };
        let scaled_sse = candidate.and_then(|candidate| {
            let score = loss(&candidate)?;
            if score < best {
                best = score;
                winner = index;
                fit = candidate;
            }
            Ok(score)
        });
        trials.push(BasisTrial { bases: inputs.iter().map(|i| i.basis).collect(), scaled_sse });
    }
    if !best.is_finite() {
        return Err(OptionError::Invalid("no admissible basis").into());
    }
    Ok(BasisSelection { fit, winner, trials })
}

/// Reuse only the earlier mixture bases. Refit weights and repeat all
/// surface checks using the current evidence, grid and wing permissions.
pub fn refit_prior_basis(current: &SurfaceFit, prior: &SurfaceFit) -> Result<SurfaceFit, SurfaceFitError> {
    if current.mode() != prior.mode() || current.rows().len() != prior.rows().len() {
        return Err(OptionError::Invalid("prior basis mode or expiry count").into());
    }
    let mut inputs = Vec::new();
    for (now, old) in current.rows().iter().zip(prior.rows()) {
        let chain = now.smile.chain();
        let past = old.smile.chain();
        let basis = old.smile.basis();
        if chain.calibration.window.as_of_unix_ms() <= past.calibration.window.as_of_unix_ms()
            || chain.market.spot().pair() != past.market.spot().pair()
            || chain.market.carry().expiry_unix_ms() != past.market.carry().expiry_unix_ms()
            || now.smile.basis().floor.to_bits() != basis.floor.to_bits()
        {
            return Err(OptionError::Invalid("incompatible prior basis").into());
        }
        inputs.push(SurfaceInput { chain, basis, left: now.left, right: now.right });
    }
    fit_option_surface(&inputs, current.surface().moneyness(), current.mode())
}

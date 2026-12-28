//! Multi-expiry premium calibration and projection onto a common K/F grid.
use crate::smooth_smile::fit_group;
use crate::surface::{TOLERANCE, validate_normalized_calls};
use crate::*;
use std::collections::HashSet;

/// Choose explicitly whether all tenors share the three mixture weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceWeights {
    PerExpiry,
    Shared,
}

/// One retained chain and its fit settings. Wings default to rejection.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceInput<'a> {
    pub chain: &'a OptionChain,
    pub basis: SmileBasis,
    pub left: WingPolicy,
    pub right: WingPolicy,
}

impl<'a> SurfaceInput<'a> {
    pub fn new(chain: &'a OptionChain, basis: SmileBasis) -> Self {
        Self { chain, basis, left: WingPolicy::Reject, right: WingPolicy::Reject }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceNode {
    pub moneyness: f64,
    pub strike: f64,
    pub region: StrikeRegion,
    pub volatility: f64,
    /// Discounted call per base divided by the quote DF and forward.
    pub normalized_call: f64,
    /// Later minus earlier normalized call at the same K/F.
    pub calendar_gap: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExpiryFit {
    pub smile: SmoothSmile,
    pub left: WingPolicy,
    pub right: WingPolicy,
    pub nodes: Vec<SurfaceNode>,
}

/// Read-only evidence and the checked grid used for book valuation.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceFit {
    mode: SurfaceWeights,
    rows: Vec<ExpiryFit>,
    surface: VolSurface,
}

impl SurfaceFit {
    pub const MODEL_VERSION: u32 = 1;
    pub fn mode(&self) -> SurfaceWeights {
        self.mode
    }
    pub fn rows(&self) -> &[ExpiryFit] {
        &self.rows
    }
    pub fn surface(&self) -> &VolSurface {
        &self.surface
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SurfaceFitError {
    #[error(transparent)]
    Option(#[from] OptionError),
    #[error("calendar crossing at K/F={x} from {earlier} to {later}, normalized calls {before} then {after}")]
    Calendar { earlier: u64, later: u64, x: f64, before: f64, after: f64 },
}

fn sample(view: &WingedSmile<'_>, m: &OptionMarket, x: f64) -> Result<SurfaceNode, OptionError> {
    let strike = positive("surface strike", x * m.forward())?;
    let region = view.region(strike)?;
    let scale = positive("discounted forward", m.carry().quote_discount() * m.forward())?;
    let normalized_call = checked("normalized call", view.call_price(strike)?.amount() / scale)?;
    let volatility = positive("surface node IV", view.volatility(strike)?)?;
    let repriced = fq_core::math::black76(OptionType::Call, 1.0, x, volatility, m.time_to_expiry_years())?.price;
    if !repriced.is_finite() || (repriced - normalized_call).abs() > TOLERANCE {
        return Err(OptionError::Invalid("surface node repricing failure"));
    }
    Ok(SurfaceNode { moneyness: x, strike, region, volatility, normalized_call, calendar_gap: None })
}

/// Refit all inputs in increasing expiry order. Reject crossings without repair.
/// The output interpolates normalized calls linearly between supplied knots.
pub fn fit_option_surface(inputs: &[SurfaceInput<'_>], grid: &[f64], mode: SurfaceWeights) -> Result<SurfaceFit, SurfaceFitError> {
    if inputs.len() < 2 || grid.len() < 2 || grid.iter().any(|x| !x.is_finite() || *x <= 0.0) || grid.windows(2).any(|w| w[0] >= w[1]) {
        return Err(OptionError::Invalid("need two expiries and increasing positive finite K/F nodes").into());
    }
    let first = inputs[0].chain;
    let mut ids = HashSet::new();
    let mut previous = 0;
    for i in inputs {
        let c = i.chain;
        let t = c.market.carry().expiry_unix_ms();
        if t <= previous || c.calibration != first.calibration || c.max_volatility.to_bits() != first.max_volatility.to_bits() {
            return Err(OptionError::Invalid("need ordered expiries, one forward snapshot and one IV cap").into());
        }
        if c.rows.iter().any(|r| !ids.insert(r.option.instrument_id())) {
            return Err(OptionError::Invalid("duplicate option identity across expiries").into());
        }
        previous = t;
    }
    let smiles = match mode {
        SurfaceWeights::PerExpiry => inputs.iter().map(|i| fit_smooth_smile(i.chain, i.basis)).collect::<Result<Vec<_>, _>>()?,
        SurfaceWeights::Shared => fit_group(&inputs.iter().map(|i| (i.chain, i.basis)).collect::<Vec<_>>())?,
    };
    let mut rows: Vec<ExpiryFit> = Vec::new();
    let mut slices = Vec::new();
    for (i, smile) in inputs.iter().zip(smiles) {
        let m = &smile.chain().market;
        let t = m.carry().expiry_unix_ms();
        let view = smile.with_wings(i.left, i.right)?;
        let mut nodes = Vec::new();
        let mut calls = Vec::new();
        let mut vols = Vec::new();
        for (j, &x) in grid.iter().enumerate() {
            let mut node = sample(&view, m, x)?;
            if j > 0 && node.strike <= grid[j - 1] * m.forward() {
                return Err(OptionError::Invalid("K/F nodes collapse to the same strike").into());
            }
            if let Some(last) = rows.last() {
                let before = last.nodes[j].normalized_call;
                let after = node.normalized_call;
                if after + TOLERANCE < before {
                    let earlier = last.smile.chain().market.carry().expiry_unix_ms();
                    return Err(SurfaceFitError::Calendar { earlier, later: t, x, before, after });
                }
                node.calendar_gap = Some(after - before);
            }
            calls.push(node.normalized_call);
            vols.push(node.volatility);
            nodes.push(node);
        }
        validate_normalized_calls(grid, &calls)?;
        slices.push(SurfaceSlice { expiry_unix_ms: t, volatilities: vols });
        rows.push(ExpiryFit { smile, left: i.left, right: i.right, nodes });
    }
    let surface = VolSurface::new(first.calibration.markets.clone(), grid.to_vec(), slices, first.max_volatility)?;
    for row in &rows {
        let t = row.smile.chain().market.carry().expiry_unix_ms();
        for node in &row.nodes {
            let iv = surface.volatility(t, node.strike)?;
            if !iv.is_finite() || iv <= 0.0 || (iv - node.volatility).abs() > 1e-8 * node.volatility.max(1.0) {
                return Err(OptionError::Invalid("surface knot IV did not round trip").into());
            }
        }
    }
    Ok(SurfaceFit { mode, rows, surface })
}

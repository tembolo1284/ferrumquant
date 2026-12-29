//! Bounded, spread-weighted mixtures of forward-preserving Black curves.
use crate::option_chain::per_base;
use crate::*;
use fq_core::math::black76;

/// Fixed by the caller. Only the three mixture weights are calibrated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmileBasis {
    pub core_vol: f64,
    pub wide_vol: f64,
    /// Fractional displacement of the two conditional forwards.
    pub shift: f64,
    /// Minimum half-spread in quote currency per base unit.
    pub floor: f64,
}

/// In chain row order. Prices are discounted quote units per base unit.
#[derive(Debug, Clone, PartialEq)]
pub struct SmileResidual {
    pub instrument_id: String,
    pub bid: f64,
    pub mid: f64,
    pub ask: f64,
    pub fitted: f64,
    pub error: f64,
    pub scaled_error: f64,
    pub outside: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SmoothSmile {
    chain: OptionChain,
    basis: SmileBasis,
    weights: [f64; 3],
    residuals: Vec<SmileResidual>,
    rms: f64,
}

impl SmileBasis {
    pub(crate) fn validate(self) -> Result<(), OptionError> {
        positive("core volatility", self.core_vol)?;
        positive("wide volatility", self.wide_vol)?;
        positive("forward shift", self.shift)?;
        positive("spread floor", self.floor)?;
        if self.core_vol >= self.wide_vol || self.shift >= 1.0 {
            return Err(OptionError::Invalid("invalid smile basis"));
        }
        Ok(())
    }

    fn prices(self, m: &OptionMarket, kind: OptionType, k: f64) -> Result<[f64; 3], OptionError> {
        let (f, v, w) = (m.forward(), self.core_vol, self.wide_vol);
        let (lo, hi) = (f * (1.0 - self.shift), f * (1.0 + self.shift));
        let price = |forward, vol| -> Result<f64, OptionError> {
            let p = black76(kind, forward, k, vol, m.time_to_expiry_years())?.price;
            Ok(checked("component price", m.carry().quote_discount() * p)?)
        };
        Ok([price(f, v)?, price(lo, w)?.midpoint(price(hi, v)?), price(lo, v)?.midpoint(price(hi, w)?)])
    }
}

fn blend(p: [f64; 3], w: [f64; 3]) -> f64 {
    p[0] * w[0] + p[1] * w[1] + p[2] * w[2]
}

// Each row is (x,y,z) for the scaled residual x*u + y*v - z.
// Minimize over u,v >= 0 and u+v <= 1. Check every closed edge.
fn solve(rows: &[[f64; 3]]) -> Result<[f64; 3], OptionError> {
    let (mut a, mut b, mut c, mut d, mut e) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &[x, y, z] in rows {
        a += x * x;
        b += x * y;
        c += y * y;
        d += x * z;
        e += y * z;
    }
    let det = checked("smile determinant", a * c - b * b)?;
    if det <= 1e-10 * (a + c).powi(2) {
        return Err(OptionError::Invalid("ill-conditioned smile basis"));
    }
    let u = checked("down weight", (c * d - b * e) / det)?;
    let v = checked("up weight", (a * e - b * d) / det)?;
    if u >= 0.0 && v >= 0.0 && v <= 1.0 - u {
        return Ok([1.0 - u - v, u, v]);
    }
    let edge = |t: f64| -> Result<f64, OptionError> { Ok(checked("edge weight", t)?.clamp(0.0, 1.0)) };
    let x = edge(d / a)?;
    let y = edge(e / c)?;
    let t = edge((d - e + c - b) / (a + c - 2.0 * b))?;
    let candidates = [[1.0 - x, x, 0.0], [1.0 - y, 0.0, y], [0.0, t, 1.0 - t]];
    let score = |w: &[f64; 3]| rows.iter().map(|[x, y, z]| (x * w[1] + y * w[2] - z).powi(2)).sum::<f64>();
    candidates.into_iter().min_by(|l, r| score(l).total_cmp(&score(r))).ok_or(OptionError::Invalid("missing edge"))
}

/// Replay the chain and minimize squared midpoint errors divided by
/// squared floored half-spreads. Each original call and put enters once.
pub fn fit_smooth_smile(input: &OptionChain, basis: SmileBasis) -> Result<SmoothSmile, OptionError> {
    fit_group(&[(input, basis)])?.pop().ok_or(OptionError::Invalid("empty smile fit"))
}

// Stack the scaled residuals, solve once and keep diagnostics by expiry.
pub(crate) fn fit_group(inputs: &[(&OptionChain, SmileBasis)]) -> Result<Vec<SmoothSmile>, OptionError> {
    let mut rows = Vec::new();
    let mut groups = Vec::new();
    for &(input, basis) in inputs {
        basis.validate()?;
        let quotes: Vec<_> = input.rows.iter().map(|r| (r.option.clone(), r.observation.clone())).collect();
        let chain = calibrate_option_chain(&input.calibration, &quotes, input.zero_bid, input.max_volatility)?;
        if chain != *input || chain.selected.len() < 3 || chain.mid.smile.is_none() {
            return Err(OptionError::Invalid("need a replayable checked midpoint smile with at least three strikes"));
        }
        let mut points = Vec::new();
        for r in &chain.rows {
            if !matches!(r.mid.outcome, IvOutcome::Solved { .. }) {
                return Err(OptionError::Invalid("unusable smile midpoint"));
            }
            let bid = per_base(r, r.bid)?;
            let mid = per_base(r, r.mid)?;
            let ask = per_base(r, r.ask)?;
            let scale = basis.floor.max(0.5 * (ask - bid));
            let p = basis.prices(&chain.market, r.option.kind(), r.option.strike())?;
            rows.push([(p[1] - p[0]) / scale, (p[2] - p[0]) / scale, (mid - p[0]) / scale]);
            points.push((p, bid, mid, ask, scale));
        }
        groups.push((chain, basis, points));
    }
    let weights = solve(&rows)?;
    groups
        .into_iter()
        .map(|(chain, basis, points)| {
            let mut residuals = Vec::new();
            let mut loss = 0.0;
            for (r, (p, bid, mid, ask, scale)) in chain.rows.iter().zip(points) {
                let fitted = checked("fitted premium", blend(p, weights))?;
                let error = checked("fit error", fitted - mid)?;
                let scaled_error = checked("scaled fit error", error / scale)?;
                loss += scaled_error * scaled_error;
                let outside = (bid - fitted).max(fitted - ask).max(0.0);
                residuals.push(SmileResidual { instrument_id: r.option.instrument_id().into(), bid, mid, ask, fitted, error, scaled_error, outside });
            }
            let rms = (checked("smile loss", loss)? / chain.rows.len() as f64).sqrt();
            Ok(SmoothSmile { chain, basis, weights, residuals, rms })
        })
        .collect()
}

impl SmoothSmile {
    pub const MODEL_VERSION: u32 = 1;
    pub fn chain(&self) -> &OptionChain {
        &self.chain
    }
    pub fn basis(&self) -> SmileBasis {
        self.basis
    }
    /// Flat, wider at the lower forward, wider at the upper forward.
    pub fn weights(&self) -> [f64; 3] {
        self.weights
    }
    pub fn residuals(&self) -> &[SmileResidual] {
        &self.residuals
    }
    /// Root mean square of dimensionless scaled errors.
    pub fn scaled_rms(&self) -> f64 {
        self.rms
    }

    /// Discounted call per base unit, inside the closed observed range.
    pub fn call_price(&self, k: f64) -> Result<Money, OptionError> {
        self.with_wings(WingPolicy::Reject, WingPolicy::Reject)?.call_price(k)
    }

    /// Inversion retains the original chain's IV search cap.
    pub fn volatility(&self, k: f64) -> Result<f64, OptionError> {
        self.with_wings(WingPolicy::Reject, WingPolicy::Reject)?.volatility(k)
    }

    /// Greeks freeze the resolved IV at the requested strike.
    pub fn value(&self, o: &EuropeanOption, contracts: f64) -> Result<OptionValuation, OptionError> {
        self.with_wings(WingPolicy::Reject, WingPolicy::Reject)?.value(o, contracts)
    }

    /// Closed strike interval of the replayed chain, including both endpoints.
    pub fn observed_range(&self) -> (f64, f64) {
        let rows = &self.chain.rows;
        (rows[0].option.strike(), rows[rows.len() - 1].option.strike())
    }

    /// Borrow this fit with independent lower and upper strike permissions.
    /// Each enabled limit must extend strictly beyond its observed endpoint.
    pub fn with_wings(&self, left: WingPolicy, right: WingPolicy) -> Result<WingedSmile<'_>, OptionError> {
        let (mut lo, mut hi) = self.observed_range();
        if let WingPolicy::MixtureTo(k) = left {
            if positive("left wing limit", k)? >= lo {
                return Err(OptionError::Invalid("left limit must be below the first strike"));
            }
            lo = k;
        }
        if let WingPolicy::MixtureTo(k) = right {
            if positive("right wing limit", k)? <= hi {
                return Err(OptionError::Invalid("right limit must exceed the last strike"));
            }
            hi = k;
        }
        Ok(WingedSmile { fit: self, lo, hi })
    }
}

/// Policy for one side of a fitted smile. The limit is an inclusive absolute strike.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum WingPolicy {
    #[default]
    Reject,
    /// Continue the same forward-preserving mixture without refitting.
    MixtureTo(f64),
}

/// InRange includes interpolation between observed strikes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrikeRegion {
    LeftWing,
    InRange,
    RightWing,
}

/// Bounded view of a single fit. The underlying evidence stays immutable.
#[derive(Debug, Clone, Copy)]
pub struct WingedSmile<'a> {
    fit: &'a SmoothSmile,
    lo: f64,
    hi: f64,
}

impl WingedSmile<'_> {
    /// Inclusive limits in quote units per base unit.
    pub fn limits(&self) -> (f64, f64) {
        (self.lo, self.hi)
    }

    /// Classify a permitted strike. No clamping or fuzzy boundary.
    pub fn region(&self, k: f64) -> Result<StrikeRegion, OptionError> {
        positive("smooth strike", k)?;
        if k < self.lo || k > self.hi {
            return Err(OptionError::Invalid("outside smooth smile range"));
        }
        let (l, r) = self.fit.observed_range();
        Ok(if k < l {
            StrikeRegion::LeftWing
        } else if k > r {
            StrikeRegion::RightWing
        } else {
            StrikeRegion::InRange
        })
    }

    /// Discounted quote per base unit. Reject collapsed wing time value.
    pub fn call_price(&self, k: f64) -> Result<Money, OptionError> {
        let region = self.region(k)?;
        let m = &self.fit.chain.market;
        let p = self.fit.basis.prices(m, OptionType::Call, k)?;
        let price = checked("smooth call", blend(p, self.fit.weights))?;
        if region != StrikeRegion::InRange {
            let d = m.carry().quote_discount();
            let upper = positive("wing upper bound", d * m.forward())?;
            if price <= d * (m.forward() - k).max(0.0) || price >= upper {
                return Err(OptionError::Invalid("unresolved wing premium"));
            }
        }
        Ok(Money::new(price, m.spot().pair().quote().clone())?)
    }

    /// Keep the chain cap. A minimum IV at solver precision is unusable on a wing.
    pub fn volatility(&self, k: f64) -> Result<f64, OptionError> {
        let price = self.call_price(k)?;
        let m = &self.fit.chain.market;
        let call = EuropeanOption::new("smooth:call", 1, m.spot().pair().clone(), OptionType::Call, k, m.carry().expiry_unix_ms(), 1.0)?;
        let iv = implied_volatility(&call, m, &price, self.fit.chain.max_volatility)?;
        if self.region(k)? != StrikeRegion::InRange && iv == 0.0 {
            return Err(OptionError::Invalid("unresolved wing IV"));
        }
        Ok(iv)
    }

    /// Same expiry and pair. Greeks freeze the resolved strike IV.
    pub fn value(&self, o: &EuropeanOption, contracts: f64) -> Result<OptionValuation, OptionError> {
        let m = &self.fit.chain.market;
        m.check_option(o)?;
        m.value(o, self.volatility(o.strike())?, contracts)
    }
}

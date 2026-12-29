//! Event-time IV comparison for inverse options with DF = spot / forward.
use crate::*;
use fq_core::math::{black76, shifted_black_implied_vol};

#[derive(Debug, Clone, PartialEq)]
pub struct InverseTick {
    pub option: EuropeanOption,
    pub source_us: u64,
    pub received_us: Option<u64>,
    pub forward: f64,
    /// Bid, mark, ask in base coin per base unit. The mark is independent.
    pub coin: [f64; 3],
    /// Published bid, mark, ask IV in percent, e.g. 55.91.
    pub iv_percent: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct InverseCheck {
    pub tick: InverseTick,
    pub as_of_us: u64,
    pub max_age_us: u64,
    /// Annualized fractions in bid, mark, ask order.
    pub recovered: [f64; 3],
    /// Recovered minus published, in volatility basis points.
    pub gap_bp: [f64; 3],
    pub mark_outside: bool,
}

/// Solve using the event clock. The replay cutoff controls eligibility only.
/// Missing receipt time permits event-only comparison at the source instant.
pub fn check_inverse_iv(tick: &InverseTick, as_of_us: u64, max_age_us: u64) -> Result<InverseCheck, OptionError> {
    let o = &tick.option;
    let t = tick.source_us;
    let end = o.expiry_unix_ms().checked_mul(1000).ok_or(OptionError::Invalid("expiry overflow"))?;
    if o.settlement() != OptionSettlement::Base || t == 0 || t > as_of_us || as_of_us >= end || as_of_us - t > max_age_us {
        return Err(OptionError::Invalid("need fresh unexpired base-settled observation"));
    }
    match tick.received_us {
        Some(r) if t <= r && r <= as_of_us => (),
        None if t == as_of_us => (),
        _ => return Err(OptionError::Invalid("invalid or missing receipt time")),
    }
    let [bid, mark, ask] = tick.coin;
    if bid > ask {
        return Err(OptionError::Invalid("crossed inverse premium"));
    }
    let x = positive("inverse K/F", o.strike() / positive("inverse forward", tick.forward)?)?;
    let years = (end - t) as f64 / 31_536_000_000_000.0;
    let (lo, hi) = match o.kind() {
        OptionType::Call => ((1.0 - x).max(0.0), 1.0),
        OptionType::Put => ((x - 1.0).max(0.0), x),
    };
    let mut recovered = [0.0; 3];
    let mut gap_bp = [0.0; 3];
    for (i, &p) in tick.coin.iter().enumerate() {
        if !(lo < p && p < hi) {
            return Err(OptionError::Invalid("inverse premium outside open IV bounds"));
        }
        let reference = positive("published IV percent", tick.iv_percent[i])?;
        let v = shifted_black_implied_vol(o.kind(), 1.0, x, years, 0.0, p, 5.0)?;
        let residual = checked("inverse repricing", black76(o.kind(), 1.0, x, v, years)?.price - p)?;
        if !(v > 0.0 && v <= 5.0) || residual.abs() > 1e-10 {
            return Err(OptionError::Invalid("inverse IV repricing failed"));
        }
        recovered[i] = v;
        gap_bp[i] = checked("IV gap", 10000.0 * (v - reference / 100.0))?;
    }
    Ok(InverseCheck { tick: tick.clone(), as_of_us, max_age_us, recovered, gap_bp, mark_outside: mark < bid || mark > ask })
}

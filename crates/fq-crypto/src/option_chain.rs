//! One-expiry option chains with side-specific smile diagnostics.
use crate::option_quote::{quote_row, verified_fit};
use crate::*;
use std::collections::HashSet;

const EPS: f64 = 1e-10;

/// C - P - DF * (F - K), in quote currency per base unit.
#[derive(Debug, Clone, PartialEq)]
pub struct ParityBand {
    pub strike: f64,
    pub low: f64,
    pub mid: f64,
    pub high: f64,
    pub consistent: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChainIssue {
    Parity(f64),
    UnusableIv(f64, IvOutcome),
    Vertical { left: f64, right: f64, slope: f64 },
    NonConvex { pivot: f64, before: f64, after: f64 },
    NonDecliningTail(f64),
    RepricedGrid(OptionError),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChainSide {
    /// One original solver outcome for each selected strike.
    pub nodes: Vec<(f64, IvOutcome)>,
    pub issues: Vec<ChainIssue>,
    pub smile: Option<VolSmile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionChain {
    pub model_version: u32,
    pub calibration: ForwardCalibration,
    pub market: OptionMarket,
    pub zero_bid: ZeroBidPolicy,
    pub max_volatility: f64,
    /// Ascending strike, call before put at equal strikes.
    pub rows: Vec<ChainRow>,
    /// One index into rows per distinct strike.
    pub selected: Vec<usize>,
    pub parity: Vec<ParityBand>,
    pub bid: ChainSide,
    pub mid: ChainSide,
    pub ask: ChainSide,
}

pub(crate) fn per_base(row: &ChainRow, p: IvPoint) -> Result<f64, OptionError> {
    let value = checked("premium per base", p.quote_per_contract / row.option.base_units_per_contract())?;
    if p.quote_per_contract > 0.0 && value == 0.0 {
        return Err(OptionError::Invalid("chain premium underflow"));
    }
    Ok(value)
}

/// Require one pair, one expiry, unique instrument IDs and at least two strikes.
/// At paired strikes prefer the put below the forward and the call otherwise.
/// A failed selected point blocks its side without substitution or deletion.
pub fn calibrate_option_chain(
    fit: &ForwardCalibration,
    quotes: &[(EuropeanOption, OptionQuote)],
    zero_bid: ZeroBidPolicy,
    max_volatility: f64,
) -> Result<OptionChain, OptionError> {
    let calibration = verified_fit(fit)?;
    let first = quotes.first().ok_or(OptionError::Invalid("empty option chain"))?;
    let market = calibration.markets.market(first.0.expiry_unix_ms())?;
    let f = market.forward();
    let df = market.carry().quote_discount();
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    let mut rows = Vec::with_capacity(quotes.len());
    for (o, q) in quotes {
        if !ids.insert(o.instrument_id()) || !keys.insert((o.strike().to_bits(), o.kind())) {
            return Err(OptionError::Invalid("duplicate option ID or strike and kind"));
        }
        rows.push(quote_row(&market, fit.window, o, q, zero_bid, max_volatility)?);
    }
    rows.sort_by_key(|r| (r.option.strike().to_bits(), r.option.kind() == OptionType::Put));
    let mut selected = Vec::new();
    let mut parity = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let call = &rows[i];
        let k = call.option.strike();
        if let Some(put) = rows.get(i + 1).filter(|p| p.option.strike().to_bits() == k.to_bits()) {
            let fair = checked("parity difference", df * (f - k))?;
            let gap = |c, p| -> Result<f64, OptionError> { Ok(checked("parity residual", per_base(call, c)? - per_base(put, p)? - fair)?) };
            let low = gap(call.bid, put.ask)?;
            let mid = gap(call.mid, put.mid)?;
            let high = gap(call.ask, put.bid)?;
            let tol = EPS * positive("parity scale", df * f.max(k))?;
            parity.push(ParityBand { strike: k, low, mid, high, consistent: low <= tol && high >= -tol });
            selected.push(if k < f { i + 1 } else { i });
            i += 2;
        } else {
            selected.push(i);
            i += 1;
        }
    }
    if selected.len() < 2 {
        return Err(OptionError::Invalid("need at least two distinct strikes"));
    }

    let side = |pick: fn(&ChainRow) -> IvPoint| -> Result<ChainSide, OptionError> {
        let mut nodes = Vec::new();
        let mut vols = Vec::new();
        let mut issues: Vec<_> = parity.iter().filter(|p| !p.consistent).map(|p| ChainIssue::Parity(p.strike)).collect();
        let (mut x, mut y, mut prev) = (0.0, positive("zero strike call", df * f)?, -1.0);
        for &index in &selected {
            let row = &rows[index];
            let k = row.option.strike();
            let point = pick(row);
            nodes.push((k, point.outcome));
            match point.outcome {
                IvOutcome::Solved { volatility, .. } => vols.push((k, volatility)),
                other => issues.push(ChainIssue::UnusableIv(k, other)),
            }
            let price = per_base(row, point)?;
            let call = match row.option.kind() {
                OptionType::Call => price,
                OptionType::Put => checked("equivalent call", price + df * (f - k))?,
            };
            let slope = checked("vertical slope", (call - y) / (k - x) / df)?;
            if !(-1.0 - EPS..=EPS).contains(&slope) {
                issues.push(ChainIssue::Vertical { left: x, right: k, slope });
            }
            if x > 0.0 && slope + EPS < prev {
                issues.push(ChainIssue::NonConvex { pivot: x, before: prev, after: slope });
            }
            (x, y, prev) = (k, call, slope);
        }
        if y > EPS * (df * f) && prev >= 0.0 {
            issues.push(ChainIssue::NonDecliningTail(x));
        }
        let smile = if issues.is_empty() {
            match VolSmile::new(market.clone(), &vols, max_volatility) {
                Ok(s) => Some(s),
                Err(e) => {
                    issues.push(ChainIssue::RepricedGrid(e));
                    None
                }
            }
        } else {
            None
        };
        Ok(ChainSide { nodes, issues, smile })
    };
    let bid = side(|r| r.bid)?;
    let mid = side(|r| r.mid)?;
    let ask = side(|r| r.ask)?;
    Ok(OptionChain { model_version: 1, calibration, market, zero_bid, max_volatility, rows, selected, parity, bid, mid, ask })
}

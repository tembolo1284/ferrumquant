//! Interpolation diagnostics for a strike excluded from surface training.
use crate::option_chain::per_base;
use crate::option_quote::quote_row;
use crate::*;

/// One long contract. Residuals are in quote units per base unit.
#[derive(Debug, Clone, PartialEq)]
pub struct StrikeScore {
    pub observation: ChainRow,
    pub prediction: OptionValuation,
    pub smooth: SmileResidual,
    pub linear: SmileResidual,
}

/// Score an already fitted surface. Exclude the whole strike before deriving
/// market inputs, fitting weights or selecting bases. No wing permissions apply.
pub fn score_unseen_strike(fit: &SurfaceFit, o: &EuropeanOption, q: &OptionQuote) -> Result<StrikeScore, OptionError> {
    let k = o.strike();
    let rows = fit.rows();
    let r =
        rows.iter().find(|r| r.smile.chain().market.carry().expiry_unix_ms() == o.expiry_unix_ms()).ok_or(OptionError::Invalid("unknown holdout expiry"))?;
    let c = r.smile.chain();
    c.market.check_option(o)?;
    if rows.iter().flat_map(|r| &r.smile.chain().rows).any(|v| v.option.instrument_id() == o.instrument_id())
        || c.rows.iter().any(|v| v.option.strike().to_bits() == k.to_bits())
    {
        return Err(OptionError::Invalid("training ID or strike in holdout"));
    }
    let x = positive("holdout K/F", k / c.market.forward())?;
    let mut before = 0.0;
    for row in rows {
        let m = &row.smile.chain().market;
        let strike = if m.carry().expiry_unix_ms() == o.expiry_unix_ms() { k } else { x * m.forward() };
        let df = positive("discounted forward", m.forward() * m.carry().quote_discount())?;
        let call = checked("holdout normalized call", row.smile.call_price(strike)?.amount() / df)?;
        if call + crate::surface::TOLERANCE < before {
            return Err(OptionError::Invalid("calendar crossing at holdout K/F"));
        }
        before = call;
    }
    let prediction = r.smile.value(o, 1.0)?;
    let control = c.mid.smile.as_ref().ok_or(OptionError::Invalid("missing midpoint smile"))?.value(o, 1.0)?;
    let obs = quote_row(&c.market, c.calibration.window, o, q, c.zero_bid, c.max_volatility)?;
    if !matches!(obs.mid.outcome, IvOutcome::Solved { .. }) {
        return Err(OptionError::Invalid("unusable holdout midpoint"));
    }
    let bid = per_base(&obs, obs.bid)?;
    let mid = per_base(&obs, obs.mid)?;
    let ask = per_base(&obs, obs.ask)?;
    let scale = r.smile.basis().floor.max(0.5 * (ask - bid));
    let score = |v: &OptionValuation| -> Result<SmileResidual, OptionError> {
        let fitted = checked("holdout per base", v.quote_value.amount() / o.base_units_per_contract())?;
        let error = checked("holdout error", fitted - mid)?;
        let scaled_error = checked("scaled holdout error", error / scale)?;
        let outside = (bid - fitted).max(fitted - ask).max(0.0);
        Ok(SmileResidual { instrument_id: o.instrument_id().into(), bid, mid, ask, fitted, error, scaled_error, outside })
    };
    Ok(StrikeScore { smooth: score(&prediction)?, linear: score(&control)?, prediction, observation: obs })
}

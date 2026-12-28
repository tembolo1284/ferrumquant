//! Two-sided European premium evidence against a verified forward snapshot.
use crate::*;
use fq_core::math::{BlackError, SolverError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PremiumUnit {
    PerContract,
    PerBaseUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeroBidPolicy {
    Reject,
    Allow,
}

/// Raw feed fields. Both premiums use the same currency and unit.
/// The instrument ID and version must match the supplied option specification.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionQuote {
    pub instrument_id: String,
    pub specification_version: u64,
    pub source_id: String,
    pub times: ObservationTimes,
    pub unit: PremiumUnit,
    pub bid: Money,
    pub ask: Money,
}

/// Residuals are model minus observed, in quote currency for one long contract.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IvOutcome {
    BelowIntrinsic,
    AtOrAboveUpper,
    SearchLimit,
    /// Minimum compatible IV of zero at solver precision.
    Minimum {
        residual: f64,
    },
    Solved {
        volatility: f64,
        residual: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IvPoint {
    pub quote_per_contract: f64,
    pub outcome: IvOutcome,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionIvReport {
    pub model_version: u32,
    pub calibration: ForwardCalibration,
    pub market: OptionMarket,
    pub option: EuropeanOption,
    pub observation: OptionQuote,
    pub zero_bid: ZeroBidPolicy,
    pub max_volatility: f64,
    /// Inclusive lower and exclusive upper in quote currency per contract.
    pub lower: f64,
    pub upper: f64,
    pub bid: IvPoint,
    pub mid: IvPoint,
    pub ask: IvPoint,
}

/// A complete diagnostic report can contain unsolved points. Check each outcome.
/// Invalid evidence or numerical failure rejects the entire observation.
pub fn calibrate_option_quote(
    fit: &ForwardCalibration,
    option: &EuropeanOption,
    q: &OptionQuote,
    zero_bid: ZeroBidPolicy,
    max_volatility: f64,
) -> Result<OptionIvReport, OptionError> {
    let calibration = verified_fit(fit)?;
    let market = calibration.markets.market(option.expiry_unix_ms())?;
    let ChainRow { option, observation, lower, upper, bid, mid, ask } = quote_row(&market, fit.window, option, q, zero_bid, max_volatility)?;
    Ok(OptionIvReport { model_version: 1, calibration, market, option, observation, zero_bid, max_volatility, lower, upper, bid, mid, ask })
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChainRow {
    pub option: EuropeanOption,
    pub observation: OptionQuote,
    pub lower: f64,
    pub upper: f64,
    pub bid: IvPoint,
    pub mid: IvPoint,
    pub ask: IvPoint,
}

pub(crate) fn verified_fit(fit: &ForwardCalibration) -> Result<ForwardCalibration, OptionError> {
    let dated: Vec<_> = fit.lines.iter().map(|line| line.observation.clone()).collect();
    let calibration = fit_forward_snapshot(fit.calibration_id.clone(), fit.window, fit.spot_observation.clone(), &dated, &fit.quote_anchor)?;
    if calibration != *fit {
        return Err(OptionError::Invalid("calibration differs from its retained inputs"));
    }
    Ok(calibration)
}

pub(crate) fn quote_row(
    market: &OptionMarket,
    window: QuoteWindow,
    option: &EuropeanOption,
    q: &OptionQuote,
    zero_bid: ZeroBidPolicy,
    max_volatility: f64,
) -> Result<ChainRow, OptionError> {
    positive("IV search bound", max_volatility)?;
    if q.instrument_id != option.instrument_id() || q.specification_version != option.specification_version() {
        return Err(OptionError::Invalid("option identity or version mismatch"));
    }
    if q.source_id.is_empty() || q.source_id.len() > 256 || q.source_id.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(OptionError::Invalid("invalid option quote source"));
    }
    window.validate_times(q.times, Some(option.expiry_unix_ms()))?;
    let (bid, ask) = (q.bid.amount(), q.ask.amount());
    if bid < 0.0 || ask <= 0.0 || bid > ask || (bid == 0.0 && zero_bid == ZeroBidPolicy::Reject) {
        return Err(OptionError::Invalid("invalid option bid or ask"));
    }
    let currency = q.bid.currency();
    if currency != q.ask.currency() || (currency != option.pair().base() && currency != option.pair().quote()) {
        return Err(OptionError::Invalid("option premium currency mismatch"));
    }
    market.check_option(option)?;
    let multiplier = option.base_units_per_contract();
    let units = match q.unit {
        PremiumUnit::PerBaseUnit => multiplier,
        PremiumUnit::PerContract => 1.0,
    };
    let fx = if currency == option.pair().base() { market.spot().price() } else { 1.0 };
    let scale = positive("discounted multiplier", multiplier * market.carry().quote_discount())?;
    let lower = market.value(option, 0.0, 1.0)?.quote_value.amount();
    let ceiling = match option.kind() {
        OptionType::Call => market.forward(),
        OptionType::Put => option.strike(),
    };
    let upper = positive("IV upper bound", scale * ceiling)?;
    if lower >= upper {
        return Err(OptionError::Invalid("collapsed IV bounds"));
    }

    let solve = |price: f64| -> Result<IvOutcome, OptionError> {
        if price < lower {
            return Ok(IvOutcome::BelowIntrinsic);
        }
        if price >= upper {
            return Ok(IvOutcome::AtOrAboveUpper);
        }
        let premium = Money::new(price, option.pair().quote().clone())?;
        let vol = match implied_volatility(option, market, &premium, max_volatility) {
            Err(OptionError::Black(BlackError::Solver(SolverError::NotBracketed { .. }))) => return Ok(IvOutcome::SearchLimit),
            result => result?,
        };
        let model = market.value(option, vol, 1.0)?.quote_value.amount();
        let residual = checked("option premium residual", model - price)?;
        if !(0.0..=max_volatility).contains(&vol) || residual.abs() > 1e-10 * upper {
            return Err(OptionError::Invalid("IV failed repricing check"));
        }
        Ok(if vol == 0.0 { IvOutcome::Minimum { residual } } else { IvOutcome::Solved { volatility: vol, residual } })
    };
    let point = |raw: f64| -> Result<IvPoint, OptionError> {
        let price = checked("one-contract quote premium", raw * units * fx)?;
        if raw > 0.0 && (price == 0.0 || price / scale == 0.0) {
            return Err(OptionError::Invalid("option premium underflow"));
        }
        Ok(IvPoint { quote_per_contract: price, outcome: solve(price)? })
    };
    let mid = bid.midpoint(ask);
    let (b, m, a) = (point(bid)?, point(mid)?, point(ask)?);
    if bid < ask && !(b.quote_per_contract < m.quote_per_contract && m.quote_per_contract < a.quote_per_contract) {
        return Err(OptionError::Invalid("option premium spread lost precision"));
    }
    Ok(ChainRow { option: option.clone(), observation: q.clone(), lower, upper, bid: b, mid: m, ask: a })
}

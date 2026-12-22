//! Conditional funding cashflow reports, in the contract's settlement currency.
//! Historical recomputations and future scenario PVs are reported separately.

use crate::{CryptoError, FinancingCurve, FundingCashflow, FundingRateSource, FundingSchedule, Money, checked};

#[derive(Debug, Clone, PartialEq)]
pub struct ValuedFundingCashflow {
    pub cashflow: FundingCashflow,
    /// None for historical flows, which are excluded from future value.
    pub discount_factor: Option<f64>,
    pub present_value: Option<Money>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FundingReport {
    pub model_version: u32,
    pub instrument_id: String,
    pub specification_version: u64,
    pub as_of_unix_ms: u64,
    pub window_start_exclusive: u64,
    pub window_end_inclusive: u64,
    pub discount_curve_id: String,
    /// Historical amounts recomputed from supplied eligible positions/rates.
    /// Not compounded forward or included in future_present_value.
    pub realized_amount: Money,
    pub announced_amount: Money,
    pub forecast_amount: Money,
    pub announced_present_value: Money,
    pub forecast_present_value: Money,
    pub future_present_value: Money,
    pub lines: Vec<ValuedFundingCashflow>,
}

/// Discount explicit future event scenarios using one same-currency curve.
/// Announced rates remain uncertain. Scenario rates, quantities and prices
/// are joint assumptions: plugging their separate expectations into a product
/// or reciprocal is NOT generally its risk-neutral expected cashflow.
/// The result is a funding leg estimate, not the fair price of a perpetual.
pub fn value_funding(
    schedule: &FundingSchedule,
    discount_curve: &FinancingCurve,
    window_start_exclusive: u64,
    window_end_inclusive: u64,
) -> Result<FundingReport, CryptoError> {
    let contract = schedule.contract();
    let now = schedule.as_of_unix_ms();
    let currency = contract.settlement_currency();
    if discount_curve.currency() != currency {
        return Err(CryptoError::Invalid("funding discount curve must match settlement currency"));
    }
    if discount_curve.as_of_unix_ms() != now {
        return Err(CryptoError::TimestampMismatch { expected: now, actual: discount_curve.as_of_unix_ms() });
    }
    let mut realized = 0.0;
    let mut announced = 0.0;
    let mut forecast = 0.0;
    let mut announced_pv = 0.0;
    let mut forecast_pv = 0.0;
    let mut lines = Vec::new();
    for cashflow in schedule.cashflows(window_start_exclusive, window_end_inclusive)? {
        let amount = cashflow.amount.amount();
        let (discount_factor, present_value) = match cashflow.event.rate().source() {
            FundingRateSource::Realized => {
                realized = checked("historical funding sum", realized + amount)?;
                (None, None)
            }
            source => {
                let df = discount_curve.discount(now, cashflow.event.payment_unix_ms())?;
                let pv = checked("funding present value", amount * df)?;
                if source == FundingRateSource::Announced {
                    announced = checked("announced funding sum", announced + amount)?;
                    announced_pv = checked("announced funding PV sum", announced_pv + pv)?;
                } else {
                    forecast = checked("forecast funding sum", forecast + amount)?;
                    forecast_pv = checked("forecast funding PV sum", forecast_pv + pv)?;
                }
                (Some(df), Some(Money::new(pv, currency.clone())?))
            }
        };
        lines.push(ValuedFundingCashflow { cashflow, discount_factor, present_value });
    }
    let money = |amount| Money::new(amount, currency.clone());
    Ok(FundingReport {
        model_version: 1,
        instrument_id: contract.instrument_id().into(),
        specification_version: contract.specification_version(),
        as_of_unix_ms: now,
        window_start_exclusive,
        window_end_inclusive,
        discount_curve_id: discount_curve.curve_id().into(),
        realized_amount: money(realized)?,
        announced_amount: money(announced)?,
        forecast_amount: money(forecast)?,
        announced_present_value: money(announced_pv)?,
        forecast_present_value: money(forecast_pv)?,
        future_present_value: money(checked("future funding PV sum", announced_pv + forecast_pv)?)?,
        lines,
    })
}

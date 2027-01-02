//! Offline cash and credit requirements for a single native margin path.
use crate::{ContractSpec, CryptoError, FinancingCurve, FuturesPosition, MarginEvent, Money, PositionReport, SettlementMark, checked, position_margin};
use CryptoError::Invalid;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct LiquidityTerms {
    pub opening_cash: Money,
    pub credit_limit: Money,
    pub borrowing: FinancingCurve,
    pub receipt_delay_ms: u64,
    pub horizon_unix_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiquidityStep {
    pub unix_ms: u64,
    pub interest: Money,
    pub debit: Money,
    pub receipt: Money,
    /// Maximum funding needed at this checkpoint, before any incoming cash.
    pub required_credit: Money,
    pub shortfall: Money,
    /// Negative balances represent debt.
    pub closing_balance: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiquidityReport {
    pub model_version: u32,
    pub margin: PositionReport,
    pub terms: LiquidityTerms,
    pub steps: Vec<LiquidityStep>,
    pub balance_at_cutoff: Money,
    pub closing_balance: Money,
    pub total_interest: Money,
    pub net_after_financing: Money,
    pub peak_credit: Money,
    pub peak_shortfall: Money,
    /// First observed gap on the grid, without interpolation.
    pub first_gap_check_unix_ms: Option<u64>,
}

/// One currency, with debits tested before receipts at each instant.
#[derive(Debug, Clone, PartialEq)]
pub struct CashPath {
    pub steps: Vec<LiquidityStep>,
    pub balance_at_cutoff: Money,
    pub closing_balance: Money,
    pub total_interest: Money,
    pub peak_credit: Money,
    pub peak_shortfall: Money,
    pub first_gap_check_unix_ms: Option<u64>,
}

/// Replay known settlements, then project their cash effects through the horizon.
/// The path continues hypothetically beyond the limit to quantify the funding gap.
pub fn margin_liquidity(
    contract: &ContractSpec,
    source: &str,
    position: FuturesPosition<'_>,
    baseline: &SettlementMark,
    events: &[MarginEvent],
    as_of_unix_ms: u64,
    terms: &LiquidityTerms,
) -> Result<LiquidityReport, CryptoError> {
    let margin = position_margin(contract, source, position, baseline, events, as_of_unix_ms, None)?;
    let path = project_cash(&margin, terms, &[])?;
    Ok(LiquidityReport {
        model_version: 1,
        net_after_financing: Money::new(margin.net_native.amount() - path.total_interest.amount(), contract.settlement_currency().clone())?,
        margin,
        terms: terms.clone(),
        steps: path.steps,
        balance_at_cutoff: path.balance_at_cutoff,
        closing_balance: path.closing_balance,
        total_interest: path.total_interest,
        peak_credit: path.peak_credit,
        peak_shortfall: path.peak_shortfall,
        first_gap_check_unix_ms: path.first_gap_check_unix_ms,
    })
}

// Additional signed settlement units have explicit cash times. Only VM receipts use the lag.
pub(crate) fn project_cash(margin: &PositionReport, terms: &LiquidityTerms, extra: &[(u64, f64)]) -> Result<CashPath, CryptoError> {
    let baseline = &margin.baseline;
    let as_of_unix_ms = margin.as_of_unix_ms;
    let unit = baseline.contract.settlement_currency();
    let money = |x| Money::new(x, unit.clone());
    let end = terms.horizon_unix_ms;
    let curve = &terms.borrowing;
    let mut last = baseline.effective_unix_ms;
    if end < as_of_unix_ms
        || curve.as_of_unix_ms() != last
        || curve.currency() != unit
        || [&terms.opening_cash, &terms.credit_limit].iter().any(|m| m.currency() != unit || m.amount() < 0.0)
    {
        return Err(Invalid("invalid liquidity times, amounts or currency"));
    }
    let mut grid = BTreeMap::<u64, (f64, f64)>::new();
    grid.entry(as_of_unix_ms).or_default();
    grid.entry(end).or_default();
    for node in curve.nodes() {
        if node.maturity_unix_ms <= end {
            grid.entry(node.maturity_unix_ms).or_default();
        }
    }
    let mut changes = margin.changes.iter().peekable();
    for flow in &margin.flows {
        let due = flow.event.due_unix_ms;
        let mark = &flow.event.mark;
        if mark.available_unix_ms > due || due > end {
            return Err(Invalid("margin evidence late or payment beyond horizon"));
        }
        while let Some(x) = changes.next_if(|x| x.settlement_sequence == mark.sequence) {
            if x.fill.available_unix_ms > due {
                return Err(Invalid("fill unavailable at margin call"));
            }
        }
        // Strictly ordered dues and one common lag give at most one of each side per time.
        let x = flow.amount.amount();
        grid.entry(due).or_default().0 = (-x).max(0.0);
        if x > 0.0 {
            let at = due.checked_add(terms.receipt_delay_ms).filter(|t| *t <= end).ok_or(Invalid("receipt beyond horizon or time overflow"))?;
            grid.entry(at).or_default().1 = x;
        }
    }
    for &(at, x) in extra {
        if at < last || at > end || !x.is_finite() {
            return Err(Invalid("invalid additional cashflow"));
        }
        let (debit, receipt) = grid.entry(at).or_default();
        *debit = checked("package debit", *debit + (-x).max(0.0))?;
        *receipt = checked("package receipt", *receipt + x.max(0.0))?;
    }
    let mut cash = terms.opening_cash.amount();
    let mut cutoff = cash;
    let mut cost = 0.0;
    let mut peak = 0.0_f64;
    let mut first = None;
    let mut steps = Vec::with_capacity(grid.len());
    let one = money(1.0)?;
    for (at, (debit, receipt)) in grid {
        let rate = curve.interest(&one, last, at)?.amount();
        if rate < 0.0 {
            return Err(Invalid("negative forward borrowing rate"));
        }
        let charge = checked("margin interest", (-cash).max(0.0) * rate)?;
        cost = checked("cumulative interest", cost + charge)?;
        cash = checked("balance before receipts", cash - charge - debit)?;
        let draw = (-cash).max(0.0);
        let gap = (draw - terms.credit_limit.amount()).max(0.0);
        if gap > 0.0 {
            first.get_or_insert(at);
        }
        peak = peak.max(draw);
        cash = checked("balance after receipts", cash + receipt)?;
        if at == as_of_unix_ms {
            cutoff = cash;
        }
        steps.push(LiquidityStep {
            unix_ms: at,
            interest: money(charge)?,
            debit: money(debit)?,
            receipt: money(receipt)?,
            required_credit: money(draw)?,
            shortfall: money(gap)?,
            closing_balance: money(cash)?,
        });
        last = at;
    }
    Ok(CashPath {
        steps,
        balance_at_cutoff: money(cutoff)?,
        closing_balance: money(cash)?,
        total_interest: money(cost)?,
        peak_credit: money(peak)?,
        peak_shortfall: money((peak - terms.credit_limit.amount()).max(0.0))?,
        first_gap_check_unix_ms: first,
    })
}

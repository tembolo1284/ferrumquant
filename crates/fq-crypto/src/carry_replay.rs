//! Offline, fixed-size long spot and short linear future held through expiry.
use crate::margin_liquidity::project_cash;
use crate::{
    CashPath, ContractKind, ContractSpec, CryptoError, FuturesPosition, LiquidityTerms, MarginEvent, Money, Payoff, PositionReport, SettlementMark, SpotQuote,
    StrategyCosts, checked, position_margin, positive,
};
use CryptoError::Invalid;

#[derive(Debug, Clone, PartialEq)]
pub struct CarryTrade {
    pub contract: ContractSpec,
    /// Positive magnitude. Spot units equal this count times the multiplier.
    pub short_contracts: f64,
    pub spot_entry: SpotQuote,
    pub spot_exit: SpotQuote,
    pub costs: StrategyCosts,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CarryReplay {
    pub model_version: u32,
    pub trade: CarryTrade,
    pub margin: PositionReport,
    pub terms: LiquidityTerms,
    pub cash: CashPath,
    pub inventory: Money,
    pub purchase: Money,
    pub sale: Money,
    pub spot_entry_cost: Money,
    pub hedge_entry_cost: Money,
    pub spot_exit_cost: Money,
    pub hedge_exit_cost: Money,
    pub total_costs: Money,
    pub spot_pnl: Money,
    /// Endpoint check only. The cash ledger already includes each variation flow.
    pub endpoint_hedge_pnl: Money,
    pub gross_pnl: Money,
    pub net_pnl: Money,
    pub hedge_residual: Money,
    pub cash_residual: Money,
}

fn reconcile(a: f64, b: f64) -> Result<f64, CryptoError> {
    let delta = checked("reconciliation", a - b)?;
    if delta.abs() > 1e-9 * a.abs().max(b.abs()).max(1.0) {
        return Err(Invalid("carry reconciliation failed"));
    }
    Ok(delta)
}

/// One quote cash account. Entry is at the known baseline mark and disposal at expiry.
/// A positive funding gap makes subsequent balances conditional on extra borrowing.
pub fn replay_carry(
    trade: &CarryTrade,
    source: &str,
    baseline: &SettlementMark,
    events: &[MarginEvent],
    as_of_unix_ms: u64,
    terms: &LiquidityTerms,
) -> Result<CarryReplay, CryptoError> {
    let c = &trade.contract;
    let ContractKind::DatedFuture { expiry_unix_ms: end } = c.kind() else {
        return Err(Invalid("require dated hedge"));
    };
    let start = baseline.effective_unix_ms;
    if c.payoff() != Payoff::Linear
        || start >= end
        || baseline.available_unix_ms != start
        || as_of_unix_ms < end
        || trade.spot_entry.pair() != c.pair()
        || trade.spot_exit.pair() != c.pair()
        || trade.spot_entry.as_of_unix_ms() != start
        || trade.spot_exit.as_of_unix_ms() != end
    {
        return Err(Invalid("invalid carry pair, timing or payoff"));
    }
    let n = positive("short contracts", trade.short_contracts)?;
    let pos = FuturesPosition { opening_lots: -1, contracts_per_lot: n, fills: &[] };
    let margin = position_margin(c, source, pos, baseline, events, as_of_unix_ms, None)?;
    let final_event = events.last().ok_or(Invalid("missing settlement"))?;
    let settle = final_event.mark.price;
    let money = |x| Money::new(x, c.pair().quote().clone());
    let q = positive("hedged units", n * c.multiplier())?;
    let purchase = trade.spot_entry.value(q)?;
    let sale = trade.spot_exit.value(q)?;
    positive("purchase", purchase.amount())?;
    positive("sale", sale.amount())?;
    let costs = trade.costs;
    let spot_entry_cost = costs.spot_entry.charge(&purchase)?;
    let hedge_entry_cost = costs.hedge_entry.charge(&c.quote_notional(-n, baseline.price)?)?;
    let spot_exit_cost = costs.spot_exit.charge(&sale)?;
    let hedge_exit_cost = costs.hedge_exit.charge(&c.quote_notional(-n, settle)?)?;
    let total = money(spot_entry_cost.amount() + hedge_entry_cost.amount() + spot_exit_cost.amount() + hedge_exit_cost.amount())?;
    let extra = [
        (start, -purchase.amount()),
        (start, -spot_entry_cost.amount()),
        (start, -hedge_entry_cost.amount()),
        (end, sale.amount()),
        (end, -spot_exit_cost.amount()),
        (final_event.due_unix_ms, -hedge_exit_cost.amount()),
    ];
    let cash = project_cash(&margin, terms, &extra)?;
    let endpoint = c.pnl(-n, baseline.price, settle)?;
    let hedge_residual = money(reconcile(margin.net_native.amount(), endpoint.amount())?)?;
    let spot = money(sale.amount() - purchase.amount())?;
    let gross = money(spot.amount() + margin.net_native.amount())?;
    let net = money(gross.amount() - total.amount() - cash.total_interest.amount())?;
    let cash_residual = money(reconcile(cash.closing_balance.amount() - terms.opening_cash.amount(), net.amount())?)?;
    Ok(CarryReplay {
        model_version: 1,
        trade: trade.clone(),
        margin,
        terms: terms.clone(),
        cash,
        inventory: Money::new(q, c.pair().base().clone())?,
        purchase,
        sale,
        spot_entry_cost,
        hedge_entry_cost,
        spot_exit_cost,
        hedge_exit_cost,
        total_costs: total,
        spot_pnl: spot,
        endpoint_hedge_pnl: endpoint,
        gross_pnl: gross,
        net_pnl: net,
        hedge_residual,
        cash_residual,
    })
}

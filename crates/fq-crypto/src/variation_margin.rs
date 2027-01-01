//! Offline variation margin for fixed and changing dated futures positions.
use crate::{ContractKind, ContractSpec, CryptoError, Money, Payoff, SpotQuote, checked, finite, positive};
use CryptoError::Invalid;
use std::collections::HashSet;

/// Independent settlement evidence. Sequence is per contract and source.
#[derive(Debug, Clone, PartialEq)]
pub struct SettlementMark {
    pub contract: ContractSpec,
    pub source_id: String,
    pub sequence: u64,
    pub effective_unix_ms: u64,
    pub available_unix_ms: u64,
    pub price: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarginEvent {
    pub mark: SettlementMark,
    pub due_unix_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariationCashflow {
    pub event: MarginEvent,
    /// Positive amounts are receivable by the position holder.
    pub amount: Money,
    pub cumulative: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariationReport {
    pub model_version: u32,
    pub as_of_unix_ms: u64,
    pub signed_contracts: f64,
    pub baseline: SettlementMark,
    pub flows: Vec<VariationCashflow>,
    pub due_by_cutoff: Money,
    pub due_later: Money,
    pub net_native: Money,
    /// Maximum cumulative deficit from zero, across all supplied due dates.
    pub peak_shortfall: Money,
    pub translation_spot: Option<SpotQuote>,
    /// Undiscounted net translated once at cutoff. None for untranslated base.
    pub net_quote_at_cutoff: Option<Money>,
}

/// Caller-supplied, uniquely identified fill. Positive lots buy.
#[derive(Debug, Clone, PartialEq)]
pub struct FuturesFill {
    pub contract: ContractSpec,
    pub fill_id: String,
    pub effective_unix_ms: u64,
    pub available_unix_ms: u64,
    pub signed_lots: i64,
    pub price: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct FuturesPosition<'a> {
    pub opening_lots: i64,
    pub contracts_per_lot: f64,
    pub fills: &'a [FuturesFill],
}

#[derive(Debug, Clone, PartialEq)]
pub struct FillEffect {
    pub fill: FuturesFill,
    pub settlement_sequence: u64,
    pub before_lots: i64,
    pub after_lots: i64,
    /// Unsigned counts split a reversal into closing and opening quantities.
    pub closed_lots: u64,
    pub opened_lots: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PositionReport {
    pub model_version: u32,
    pub as_of_unix_ms: u64,
    pub opening_lots: i64,
    pub contracts_per_lot: f64,
    pub changes: Vec<FillEffect>,
    /// Zero after final settlement. Otherwise the position at the last supplied mark.
    pub remaining_lots: i64,
    pub baseline: SettlementMark,
    pub flows: Vec<VariationCashflow>,
    pub due_by_cutoff: Money,
    pub due_later: Money,
    pub net_native: Money,
    /// Maximum cumulative deficit from zero, across all supplied due dates.
    pub peak_shortfall: Money,
    pub translation_spot: Option<SpotQuote>,
    /// Undiscounted net translated once at cutoff. None for untranslated base.
    pub net_quote_at_cutoff: Option<Money>,
}

/// Replay consecutive official settlements after an already settled baseline.
/// Caller supplies the eligible quantity and schedule. Actual posting is unknown.
pub fn variation_margin(
    contract: &ContractSpec,
    source: &str,
    signed_contracts: f64,
    baseline: &SettlementMark,
    events: &[MarginEvent],
    as_of_unix_ms: u64,
    spot: Option<&SpotQuote>,
) -> Result<VariationReport, CryptoError> {
    finite("signed contracts", signed_contracts)?;
    if signed_contracts == 0.0 {
        return Err(Invalid("require a nonzero position"));
    }
    let position = FuturesPosition { opening_lots: if signed_contracts > 0.0 { 1 } else { -1 }, contracts_per_lot: signed_contracts.abs(), fills: &[] };
    let r = position_margin(contract, source, position, baseline, events, as_of_unix_ms, spot)?;
    Ok(VariationReport {
        model_version: 1,
        as_of_unix_ms,
        signed_contracts,
        baseline: r.baseline,
        flows: r.flows,
        due_by_cutoff: r.due_by_cutoff,
        due_later: r.due_later,
        net_native: r.net_native,
        peak_shortfall: r.peak_shortfall,
        translation_spot: r.translation_spot,
        net_quote_at_cutoff: r.net_quote_at_cutoff,
    })
}

/// Replay fills strictly between official marks. Only settlement events generate cashflows.
pub fn position_margin(
    contract: &ContractSpec,
    source: &str,
    position: FuturesPosition<'_>,
    baseline: &SettlementMark,
    events: &[MarginEvent],
    as_of_unix_ms: u64,
    spot: Option<&SpotQuote>,
) -> Result<PositionReport, CryptoError> {
    let ContractKind::DatedFuture { expiry_unix_ms: expiry } = contract.kind() else {
        return Err(Invalid("variation margin requires a dated future"));
    };
    if events.is_empty() {
        return Err(Invalid("require at least one settlement"));
    }
    let FuturesPosition { opening_lots, contracts_per_lot, fills } = position;
    positive("contracts per lot", contracts_per_lot)?;
    let contracts = |q: i64| {
        if q.unsigned_abs() >= (1_u64 << 53) {
            return Err(Invalid("lot count outside exact range"));
        }
        checked("contract count", q as f64 * contracts_per_lot)
    };
    let mut lots = opening_lots;
    let mut ids = HashSet::new();
    let mut pending = fills.iter().peekable();
    let mut changes = Vec::new();
    if source.is_empty() || source.len() > 256 || source.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Invalid("invalid settlement source"));
    }
    let validate = |m: &SettlementMark| {
        if &m.contract != contract || m.source_id != source {
            return Err(Invalid("settlement contract or source mismatch"));
        }
        if m.effective_unix_ms > expiry || m.available_unix_ms < m.effective_unix_ms || m.available_unix_ms > as_of_unix_ms {
            return Err(Invalid("invalid or unavailable settlement time"));
        }
        positive("settlement price", m.price)?;
        Ok(())
    };
    validate(baseline)?;
    let money = |x| Money::new(x, contract.settlement_currency().clone());
    let mut prev = baseline;
    let mut due = baseline.effective_unix_ms;
    let mut net = 0.0;
    let mut peak = 0.0_f64;
    let mut now = 0.0;
    let mut later = 0.0;
    let mut flows = Vec::with_capacity(events.len());
    for e in events {
        let m = &e.mark;
        validate(m)?;
        if prev.sequence.checked_add(1) != Some(m.sequence) || m.effective_unix_ms <= prev.effective_unix_ms || m.available_unix_ms < prev.available_unix_ms {
            return Err(Invalid("nonconsecutive or unordered settlement marks"));
        }
        if e.due_unix_ms < m.effective_unix_ms || e.due_unix_ms <= due {
            return Err(Invalid("invalid or unordered margin due time"));
        }
        // Accrue each price move on the position held before the next fill.
        let mut price = prev.price;
        let mut time = prev.effective_unix_ms;
        let mut accrued = 0.0;
        while let Some(f) = pending.next_if(|f| f.effective_unix_ms <= m.effective_unix_ms) {
            let id = f.fill_id.as_str();
            if &f.contract != contract
                || f.signed_lots == 0
                || id.is_empty()
                || id.len() > 256
                || id.chars().any(|x| x.is_control() || x.is_whitespace())
                || !ids.insert(id)
            {
                return Err(Invalid("invalid or duplicate futures fill"));
            }
            if f.effective_unix_ms <= time
                || f.effective_unix_ms == m.effective_unix_ms
                || f.available_unix_ms < f.effective_unix_ms
                || f.available_unix_ms > as_of_unix_ms
            {
                return Err(Invalid("ambiguous, unordered or unavailable fill"));
            }
            let delta = f.signed_lots;
            contracts(delta)?;
            let after = lots.checked_add(delta).ok_or(Invalid("lot overflow"))?;
            contracts(after)?;
            let closed = if delta.signum() != lots.signum() { lots.unsigned_abs().min(delta.unsigned_abs()) } else { 0 };
            accrued = checked("fill interval", accrued + contract.pnl(contracts(lots)?, price, f.price)?.amount())?;
            changes.push(FillEffect {
                fill: f.clone(),
                settlement_sequence: m.sequence,
                before_lots: lots,
                after_lots: after,
                closed_lots: closed,
                opened_lots: delta.unsigned_abs() - closed,
            });
            lots = after;
            price = f.price;
            time = f.effective_unix_ms;
        }
        let tail = contract.pnl(contracts(lots)?, price, m.price)?;
        let amount = money(checked("settlement interval", accrued + tail.amount())?)?;
        net = checked("variation margin sum", net + amount.amount())?;
        peak = peak.max(-net);
        due = e.due_unix_ms;
        if due <= as_of_unix_ms {
            now = net;
        } else {
            later = checked("future variation margin sum", later + amount.amount())?;
        }
        flows.push(VariationCashflow { event: e.clone(), amount, cumulative: money(net)? });
        prev = m;
    }
    if as_of_unix_ms >= expiry && prev.effective_unix_ms != expiry {
        return Err(Invalid("missing final settlement at expiry"));
    }
    if pending.next().is_some() {
        return Err(Invalid("fill after last settlement"));
    }
    let net_native = money(net)?;
    let net_quote_at_cutoff = match (contract.payoff(), spot) {
        (Payoff::Linear, None) => Some(net_native.clone()),
        (Payoff::Linear, Some(_)) => return Err(Invalid("linear margin already settles in quote")),
        (Payoff::Inverse, None) => None,
        (Payoff::Inverse, Some(s)) => {
            if s.pair() != contract.pair() || s.as_of_unix_ms() != as_of_unix_ms {
                return Err(Invalid("require same-pair spot at cutoff"));
            }
            Some(s.value(net)?)
        }
    };
    Ok(PositionReport {
        model_version: 1,
        as_of_unix_ms,
        opening_lots,
        contracts_per_lot,
        changes,
        remaining_lots: if prev.effective_unix_ms == expiry { 0 } else { lots },
        baseline: baseline.clone(),
        flows,
        due_by_cutoff: money(now)?,
        due_later: money(later)?,
        net_native,
        peak_shortfall: money(peak)?,
        translation_spot: spot.cloned(),
        net_quote_at_cutoff,
    })
}

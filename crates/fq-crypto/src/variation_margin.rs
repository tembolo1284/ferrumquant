//! Offline variation margin for an unchanged dated futures position.
use crate::{ContractKind, ContractSpec, CryptoError, Money, Payoff, SpotQuote, checked, finite, positive};
use CryptoError::Invalid;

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
    let ContractKind::DatedFuture { expiry_unix_ms: expiry } = contract.kind() else {
        return Err(Invalid("variation margin requires a dated future"));
    };
    finite("signed contracts", signed_contracts)?;
    if signed_contracts == 0.0 || events.is_empty() {
        return Err(Invalid("require a nonzero position and at least one settlement"));
    }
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
        let amount = contract.pnl(signed_contracts, prev.price, m.price)?;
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
    Ok(VariationReport {
        model_version: 1,
        as_of_unix_ms,
        signed_contracts,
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

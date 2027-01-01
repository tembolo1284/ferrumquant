//! Undiscounted cash economics of one unchanged European position held to expiry.
use crate::{AssetPair, Money, OptionCashflow, OptionError, PremiumUnit, SpotQuote, SurfacePosition, checked};
use OptionError::Invalid;

/// Availability covers the entire event, including the fee, any spot and entry premium.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionCashEvent {
    pub effective_unix_ms: u64,
    pub available_unix_ms: u64,
    /// Nonnegative total charge for the position, in base or quote.
    pub fee: Money,
    pub spot: Option<SpotQuote>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionEntry {
    pub position: SurfacePosition,
    /// Unsigned price. A long pays it and a short receives it.
    pub premium: Money,
    pub unit: PremiumUnit,
    pub event: OptionCashEvent,
}

/// Historical economics through the contractual due time. No posting is inferred.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpiryPnl {
    pub model_version: u32,
    pub entry: OptionEntry,
    pub cashflow: OptionCashflow,
    pub payment: OptionCashEvent,
    pub premium_cash: Money,
    pub net_base_cash: Money,
    pub net_quote_cash: Money,
    pub gross_quote: Money,
    pub fees_quote: Money,
    pub net_quote_pnl: Money,
    /// Change on the base payout from fixing to due, included in gross_quote.
    pub fixing_to_due: Money,
    /// Effect of retaining the net base entry cash until due.
    pub entry_retranslation: Money,
    pub retained_quote_value: Money,
}

impl OptionCashEvent {
    fn validate(&self, pair: &AssetPair, cutoff: u64) -> Result<(), OptionError> {
        if self.effective_unix_ms > self.available_unix_ms || self.available_unix_ms > cutoff {
            return Err(Invalid("require event <= availability <= cutoff"));
        }
        if self.fee.amount() < 0.0 {
            return Err(Invalid("negative option fee"));
        }
        if let Some(s) = &self.spot {
            if s.pair() != pair || s.as_of_unix_ms() != self.effective_unix_ms {
                return Err(Invalid("option cash spot pair or time mismatch"));
            }
        }
        Ok(())
    }

    fn rate(&self) -> Result<f64, OptionError> {
        self.spot.as_ref().map(SpotQuote::price).ok_or(Invalid("missing event spot for base cash"))
    }

    fn translate(&self, (base, quote): (f64, f64)) -> Result<f64, OptionError> {
        if base == 0.0 { Ok(quote) } else { product(base, self.rate()?) }
    }
}

fn product(x: f64, y: f64) -> Result<f64, OptionError> {
    let z = checked("option cash product", x * y)?;
    if z == 0.0 && x != 0.0 && y != 0.0 {
        return Err(Invalid("option cash underflow"));
    }
    Ok(z)
}

/// Translate each leg at its own event time and separately mark retained balances at due.
/// The cutoff is the one used to construct the verified cashflow.
pub fn expiry_pnl(entry: &OptionEntry, flow: &OptionCashflow, payment: &OptionCashEvent) -> Result<ExpiryPnl, OptionError> {
    let option = entry.position.option();
    let n = entry.position.signed_contracts();
    if option != &flow.fixing().option || n == 0.0 || n.to_bits() != flow.signed_contracts().to_bits() {
        return Err(Invalid("require the same nonzero position through expiry"));
    }
    let start = &entry.event;
    if start.effective_unix_ms >= option.expiry_unix_ms() || payment.effective_unix_ms != flow.due_unix_ms() {
        return Err(Invalid("entry must precede expiry and payment must match due time"));
    }
    let pair = option.pair();
    start.validate(pair, flow.as_of_unix_ms())?;
    payment.validate(pair, flow.as_of_unix_ms())?;
    if entry.premium.amount() < 0.0 {
        return Err(Invalid("negative option premium"));
    }
    let units = match entry.unit {
        PremiumUnit::PerContract => n,
        PremiumUnit::PerBaseUnit => product(n, option.base_units_per_contract())?,
    };
    let premium_cash = Money::new(product(-units, entry.premium.amount())?, entry.premium.currency().clone())?;
    let split = |m: &Money| {
        if m.currency() == pair.base() {
            Ok((m.amount(), 0.0))
        } else if m.currency() == pair.quote() {
            Ok((0.0, m.amount()))
        } else {
            Err(Invalid("option cash outside contract pair"))
        }
    };
    let p = split(&premium_cash)?;
    let s = split(flow.native())?;
    let a = split(&start.fee)?;
    let b = split(&payment.fee)?;
    let quote = |x| Money::new(x, pair.quote().clone());
    let gross_quote = quote(start.translate(p)? + payment.translate(s)?)?;
    let fees_quote = quote(start.translate(a)? + payment.translate(b)?)?;
    let net_base_cash = Money::new((p.0 + s.0) - (a.0 + b.0), pair.base().clone())?;
    let net_quote_cash = quote((p.1 + s.1) - (a.1 + b.1))?;
    let retained = net_quote_cash.amount() + payment.translate((net_base_cash.amount(), 0.0))?;
    let opening = p.0 - a.0;
    let fx = if opening == 0.0 { 0.0 } else { product(opening, payment.rate()? - start.rate()?)? };
    let move_to_due = if s.0 == 0.0 { 0.0 } else { product(s.0, payment.rate()? - flow.fixing().price)? };
    Ok(ExpiryPnl {
        model_version: 1,
        entry: entry.clone(),
        cashflow: flow.clone(),
        payment: payment.clone(),
        premium_cash,
        net_base_cash,
        net_quote_cash,
        net_quote_pnl: quote(gross_quote.amount() - fees_quote.amount())?,
        gross_quote,
        fees_quote,
        fixing_to_due: quote(move_to_due)?,
        entry_retranslation: quote(fx)?,
        retained_quote_value: quote(retained)?,
    })
}

//! Offline valuation of a supplied pool against one settlement requirement.
use crate::{Asset, CryptoError, Money, PriceObservation, QuoteInstrument, QuoteWindow, checked, positive};
use CryptoError::Invalid;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq)]
pub struct CollateralLot {
    pub lot_id: String,
    pub quantity: Money,
}

/// Absolute haircut levels. Price drop is relative to the observed bid.
#[derive(Debug, Clone, PartialEq)]
pub struct CollateralTerms {
    pub asset: Asset,
    pub spot: Option<PriceObservation>,
    pub haircut_bps: u16,
    pub stressed_haircut_bps: u16,
    pub price_drop_bps: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollateralLine {
    pub lot: CollateralLot,
    pub terms: CollateralTerms,
    pub gross: Money,
    pub adjusted: Money,
    pub stressed_gross: Money,
    pub stressed_adjusted: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollateralCoverage {
    pub gross: Money,
    pub haircut: Money,
    pub adjusted: Money,
    pub surplus: Money,
    pub shortfall: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollateralReport {
    pub model_version: u32,
    pub requirement: Money,
    pub window: QuoteWindow,
    pub source_id: String,
    pub lines: Vec<CollateralLine>,
    pub base: CollateralCoverage,
    pub stressed: CollateralCoverage,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn retain(bps: u16) -> f64 {
    f64::from(10_000 - bps) / 10_000.0
}

/// Values long quantities in the requirement currency. No balance is posted or reserved.
pub fn collateral_coverage(
    requirement: &Money,
    lots: &[CollateralLot],
    terms: &[CollateralTerms],
    source: &str,
    window: QuoteWindow,
) -> Result<CollateralReport, CryptoError> {
    if requirement.amount() < 0.0 || !valid_id(source) {
        return Err(Invalid("invalid collateral requirement or source"));
    }
    let unit = requirement.currency();
    let money = |x| Money::new(x, unit.clone());
    let mut prices = BTreeMap::new();
    for t in terms {
        if t.haircut_bps > t.stressed_haircut_bps || t.stressed_haircut_bps > 10_000 || t.price_drop_bps > 10_000 {
            return Err(Invalid("invalid collateral stress or haircut"));
        }
        let bid = match &t.spot {
            None if &t.asset == unit && t.price_drop_bps == 0 => 1.0,
            Some(q) if q.instrument() == QuoteInstrument::Spot && q.source_id() == source && q.pair().base() == &t.asset && q.pair().quote() == unit => {
                window.validate(q)?;
                q.prices().bid()
            }
            _ => return Err(Invalid("require direct spot from expected source or unconverted cash")),
        };
        if prices.insert(&t.asset, (t, bid)).is_some() {
            return Err(Invalid("duplicate collateral terms"));
        }
    }
    let mut ordered = BTreeMap::new();
    for lot in lots {
        positive("collateral quantity", lot.quantity.amount())?;
        if !valid_id(&lot.lot_id) || ordered.insert(&lot.lot_id, lot).is_some() {
            return Err(Invalid("invalid or duplicate collateral lot"));
        }
    }
    let mut used = BTreeSet::new();
    let mut lines = Vec::with_capacity(lots.len());
    let mut totals = [0.0; 4];
    for lot in ordered.into_values() {
        let asset = lot.quantity.currency();
        let &(t, bid) = prices.get(asset).ok_or(Invalid("missing collateral terms"))?;
        used.insert(asset);
        let gross = checked("collateral mark", lot.quantity.amount() * bid)?;
        let adjusted = gross * retain(t.haircut_bps);
        let stressed_gross = gross * retain(t.price_drop_bps);
        let stressed_adjusted = stressed_gross * retain(t.stressed_haircut_bps);
        for (sum, x) in totals.iter_mut().zip([gross, adjusted, stressed_gross, stressed_adjusted]) {
            *sum = checked("collateral total", *sum + x)?;
        }
        lines.push(CollateralLine {
            lot: lot.clone(),
            terms: t.clone(),
            gross: money(gross)?,
            adjusted: money(adjusted)?,
            stressed_gross: money(stressed_gross)?,
            stressed_adjusted: money(stressed_adjusted)?,
        });
    }
    if used.len() != prices.len() {
        return Err(Invalid("unused collateral terms"));
    }
    let coverage = |gross: f64, adjusted: f64| -> Result<CollateralCoverage, CryptoError> {
        let net = adjusted - requirement.amount();
        Ok(CollateralCoverage {
            gross: money(gross)?,
            haircut: money(gross - adjusted)?,
            adjusted: money(adjusted)?,
            surplus: money(net.max(0.0))?,
            shortfall: money((-net).max(0.0))?,
        })
    };
    Ok(CollateralReport {
        model_version: 1,
        requirement: requirement.clone(),
        window,
        source_id: source.into(),
        lines,
        base: coverage(totals[0], totals[1])?,
        stressed: coverage(totals[2], totals[3])?,
    })
}

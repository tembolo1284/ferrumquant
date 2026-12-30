//! Same-time risk under a fixed, ordered menu of candidate bases.
use crate::option_quote_risk::change;
use crate::*;

/// The quote total and native leg changes describe the same book.
#[derive(Debug, Clone, PartialEq)]
pub struct Repricing {
    pub book: SurfaceBookValue,
    pub quote_pnl: Money,
    pub legs: Vec<SurfaceLegPnl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BasisShock {
    pub frozen: Repricing,
    /// Includes base PV, original positions, raw moves and refitted evidence.
    pub fixed: SurfaceScenario,
    pub reselected: Repricing,
    pub search: BasisSelection,
    pub switched_expiries: Vec<u64>,
}

/// Slopes are per unit of premium in quote per base. Kinks can dominate curvature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuoteDifferences {
    pub left: f64,
    pub right: f64,
    pub slope: f64,
    pub curvature: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BasisBucket {
    pub bump: PremiumBump,
    pub down: BasisShock,
    pub up: BasisShock,
    pub frozen: QuoteDifferences,
    pub fixed: QuoteDifferences,
    pub reselected: QuoteDifferences,
}

/// Select once on the unshocked inputs. Borrow the exact same menu for every run.
#[derive(Debug)]
pub struct BasisRisk<'a> {
    seed: &'a SurfaceFit,
    menu: &'a [&'a [SmileBasis]],
    base: BasisSelection,
}

impl<'a> BasisRisk<'a> {
    pub fn new(seed: &'a SurfaceFit, menu: &'a [&'a [SmileBasis]]) -> Result<Self, SurfaceFitError> {
        Ok(Self { seed, menu, base: select_surface_basis(seed, menu)? })
    }
    pub fn base(&self) -> &BasisSelection {
        &self.base
    }

    /// Freeze each leg's original IV, refit the selected bases, then search again.
    /// All three use the same shocked market strip and signed contracts.
    pub fn compare(&self, p: &[SurfacePosition], moves: &[SurfaceMove]) -> Result<BasisShock, SurfaceFitError> {
        let fixed = run_surface_scenario(&self.base.fit, p, moves)?;
        let view = fixed.shocked_fit.surface();
        let markets = view.markets();
        let s0 = self.base.fit.surface().markets().spot().price();
        let s1 = markets.spot().price();
        let price = |book: SurfaceBookValue| -> Result<Repricing, OptionError> {
            let quote_pnl = change(&fixed.base.quote_value, &book.quote_value)?;
            let legs = fixed.base.legs.iter().zip(&book.legs).map(|(a, b)| surface_scenario::pnl(a, b, s0, s1)).collect::<Result<_, _>>()?;
            Ok(Repricing { book, quote_pnl, legs })
        };
        let values = p
            .iter()
            .zip(&fixed.base.legs)
            .map(|(pos, v)| markets.market(pos.option().expiry_unix_ms())?.value(pos.option(), v.volatility, pos.signed_contracts()));
        let frozen = price(option_book::aggregate(view, values)?)?;
        let search = surface_basis::search(&fixed.shocked_fit, self.seed, self.menu)?;
        let reselected = price(value_option_book(search.fit.surface(), p)?)?;
        let switched_expiries = self
            .base
            .fit
            .rows()
            .iter()
            .zip(search.fit.rows())
            .filter(|(a, b)| a.smile.basis() != b.smile.basis())
            .map(|(a, _)| a.smile.chain().market.carry().expiry_unix_ms())
            .collect();
        Ok(BasisShock { frozen, fixed, reselected, search, switched_expiries })
    }

    /// Both directions start at the selected base. Reject incomplete differences.
    pub fn premium(&self, p: &[SurfacePosition], b: &PremiumBump) -> Result<BasisBucket, PremiumRiskError> {
        let h = b.quote_per_base.amount();
        if h <= 0.0 || b.quote_per_base.currency() != self.seed.surface().markets().spot().pair().quote() {
            return Err(OptionError::Invalid("need a positive quote premium step").into());
        }
        let run = |direction, amount| {
            let shift = Money::new(amount, b.quote_per_base.currency().clone()).map_err(OptionError::from)?;
            let m = SurfaceMove::Premium { instrument_id: b.instrument_id.clone(), specification_version: b.specification_version, shift };
            self.compare(p, &[m]).map_err(|source| PremiumRiskError::Shock { instrument_id: b.instrument_id.clone(), direction, source })
        };
        let down = run(PremiumDirection::Down, -h)?;
        let up = run(PremiumDirection::Up, h)?;
        let diff = |d: &Money, u: &Money| -> Result<QuoteDifferences, OptionError> {
            let (d, u) = (d.amount(), u.amount());
            Ok(QuoteDifferences {
                left: checked("left slope", -d / h)?,
                right: checked("right slope", u / h)?,
                slope: checked("central slope", u.midpoint(-d) / h)?,
                curvature: checked("curvature", (u + d) / h / h)?,
            })
        };
        Ok(BasisBucket {
            bump: b.clone(),
            frozen: diff(&down.frozen.quote_pnl, &up.frozen.quote_pnl)?,
            fixed: diff(&down.fixed.quote_pnl, &up.fixed.quote_pnl)?,
            reselected: diff(&down.reselected.quote_pnl, &up.reselected.quote_pnl)?,
            down,
            up,
        })
    }
}

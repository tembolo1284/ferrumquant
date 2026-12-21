//! Spot conversion, financing factors, observed basis, and funding scenarios.
//!
//! Timestamps are UTC Unix milliseconds. Carry and annualized basis use
//! ACT/365F with intraday fractions. The caller establishes feed validity,
//! clock alignment, dataset identity, and whether quotes are executable.
//! Equal timestamps alone do not establish source quality or live freshness.

use fq_core::time::Date;
use fq_rates::curve::DiscountCurve;

use crate::{AssetPair, ContractKind, ContractSpec, CryptoError, Money, Payoff, checked, finite, positive};

const MILLIS_PER_DAY: u64 = 86_400_000;
const MILLIS_PER_YEAR: f64 = 365.0 * MILLIS_PER_DAY as f64;

#[derive(Debug, Clone, PartialEq)]
pub struct SpotQuote {
    pair: AssetPair,
    price: f64,
    as_of_unix_ms: u64,
}

impl SpotQuote {
    pub fn new(pair: AssetPair, price: f64, as_of_unix_ms: u64) -> Result<Self, CryptoError> {
        positive("spot price", price)?;
        Ok(Self { pair, price, as_of_unix_ms })
    }

    pub fn pair(&self) -> &AssetPair {
        &self.pair
    }

    pub fn price(&self) -> f64 {
        self.price
    }

    pub fn as_of_unix_ms(&self) -> u64 {
        self.as_of_unix_ms
    }

    /// Signed quote-currency value of a base-currency holding before costs.
    pub fn value(&self, signed_base_units: f64) -> Result<Money, CryptoError> {
        finite("base units", signed_base_units)?;
        Money::new(checked("spot value", signed_base_units * self.price)?, self.pair.quote().clone())
    }

    /// Convert base to quote, or quote to base, at this explicit rate.
    /// No third-currency routing or stablecoin-parity assumption is applied.
    pub fn convert(&self, money: &Money) -> Result<Money, CryptoError> {
        let (amount, currency) = if money.currency() == self.pair.base() {
            (money.amount() * self.price, self.pair.quote())
        } else if money.currency() == self.pair.quote() {
            (money.amount() / self.price, self.pair.base())
        } else {
            return Err(CryptoError::CurrencyNotInPair { currency: money.currency().clone(), pair: self.pair.clone() });
        };
        Money::new(checked("currency conversion", amount)?, currency.clone())
    }
}

/// Base-yield and quote-financing discount factors over one explicit horizon.
/// The forward benchmark is `S * DF_base / DF_quote`, assuming the supplied
/// financing/yield is available and deterministic. This is a spot-forward
/// economics benchmark, not a model of futures margining or inverse-contract
/// convexity. Transaction costs, borrow constraints, and credit are separate.
#[derive(Debug, Clone, PartialEq)]
pub struct CarryFactors {
    pair: AssetPair,
    as_of_unix_ms: u64,
    expiry_unix_ms: u64,
    base_discount: f64,
    quote_discount: f64,
}

impl CarryFactors {
    /// Discount factors run from `as_of_unix_ms` to `expiry_unix_ms`.
    pub fn new(pair: AssetPair, as_of_unix_ms: u64, expiry_unix_ms: u64, base_discount: f64, quote_discount: f64) -> Result<Self, CryptoError> {
        horizon_years(as_of_unix_ms, expiry_unix_ms)?;
        positive("base discount factor", base_discount)?;
        positive("quote discount factor", quote_discount)?;
        Ok(Self { pair, as_of_unix_ms, expiry_unix_ms, base_discount, quote_discount })
    }

    /// Resolve two existing ACT/365F curves at exact intraday timestamps.
    /// Curves share a reference date interpreted as UTC midnight. Ratios
    /// remove carry before the quote's as-of time. Curve extrapolation follows
    /// the existing `DiscountCurve` policy; no new extrapolator is introduced.
    pub fn from_curves(
        pair: AssetPair,
        as_of_unix_ms: u64,
        expiry_unix_ms: u64,
        base_yield: &DiscountCurve,
        quote_financing: &DiscountCurve,
    ) -> Result<Self, CryptoError> {
        horizon_years(as_of_unix_ms, expiry_unix_ms)?;
        let reference = base_yield.reference_date();
        if reference != quote_financing.reference_date() {
            return Err(CryptoError::CurveReference { base: reference, quote: quote_financing.reference_date() });
        }
        let start = curve_time(reference, as_of_unix_ms)?;
        let end = curve_time(reference, expiry_unix_ms)?;
        let base_start = positive("base starting discount", base_yield.discount_t(start))?;
        let base_end = positive("base expiry discount", base_yield.discount_t(end))?;
        let quote_start = positive("quote starting discount", quote_financing.discount_t(start))?;
        let quote_end = positive("quote expiry discount", quote_financing.discount_t(end))?;
        Self::new(pair, as_of_unix_ms, expiry_unix_ms, base_end / base_start, quote_end / quote_start)
    }

    pub fn pair(&self) -> &AssetPair {
        &self.pair
    }

    pub fn as_of_unix_ms(&self) -> u64 {
        self.as_of_unix_ms
    }

    pub fn expiry_unix_ms(&self) -> u64 {
        self.expiry_unix_ms
    }

    pub fn base_discount(&self) -> f64 {
        self.base_discount
    }

    pub fn quote_discount(&self) -> f64 {
        self.quote_discount
    }

    /// Forward price in quote units per base unit.
    pub fn forward_price(&self, spot: &SpotQuote) -> Result<f64, CryptoError> {
        matching_pair(&self.pair, spot.pair())?;
        matching_time(self.as_of_unix_ms, spot.as_of_unix_ms())?;
        let price = checked("carry forward", spot.price() * (self.base_discount / self.quote_discount))?;
        if price <= 0.0 {
            return Err(CryptoError::Arithmetic("carry forward"));
        }
        Ok(price)
    }
}

/// Observed quoted-price basis, independent of contract size and position.
/// Annualization uses ACT/365F. This is gross basis, not a guaranteed return
/// or net financed strategy P&L. Inverse prices can be compared here, but a
/// quoted basis does not establish a linear cash-and-carry replication.
#[derive(Debug, Clone, PartialEq)]
pub struct BasisReport {
    pub instrument_id: String,
    pub specification_version: u64,
    pub pair: AssetPair,
    pub payoff: Payoff,
    pub as_of_unix_ms: u64,
    pub expiry_unix_ms: u64,
    pub time_to_expiry_years: f64,
    pub spot_price: f64,
    pub futures_price: f64,
    /// Quote units per base unit: futures minus spot.
    pub basis_per_base: f64,
    /// `(futures - spot) / spot`, as a fraction rather than percent.
    pub relative_basis: f64,
    /// `relative_basis / time_to_expiry_years`.
    pub simple_annualized_basis: f64,
    /// `ln(futures / spot) / time_to_expiry_years`.
    pub continuously_compounded_basis: f64,
}

impl BasisReport {
    pub fn from_quotes(spot: &SpotQuote, future: &ContractSpec, futures_price: f64, futures_as_of_unix_ms: u64) -> Result<Self, CryptoError> {
        matching_pair(spot.pair(), future.pair())?;
        matching_time(spot.as_of_unix_ms(), futures_as_of_unix_ms)?;
        positive("futures price", futures_price)?;
        let ContractKind::DatedFuture { expiry_unix_ms } = future.kind() else {
            return Err(CryptoError::Invalid("annualized expiry basis requires a dated future"));
        };
        let time_to_expiry_years = horizon_years(spot.as_of_unix_ms(), expiry_unix_ms)?;
        let basis_per_base = checked("quoted basis", futures_price - spot.price())?;
        let relative_basis = checked("relative basis", basis_per_base / spot.price())?;
        let simple_annualized_basis = checked("annualized basis", relative_basis / time_to_expiry_years)?;
        // Preserve a small spread's precision; use separate logs for extreme
        // ratios where the relative basis can round all the way down to -1.
        let log_ratio = if relative_basis.abs() < 0.5 { relative_basis.ln_1p() } else { futures_price.ln() - spot.price().ln() };
        let continuously_compounded_basis = checked("log basis", log_ratio / time_to_expiry_years)?;
        Ok(Self {
            instrument_id: future.instrument_id().into(),
            specification_version: future.specification_version(),
            pair: spot.pair().clone(),
            payoff: future.payoff(),
            as_of_unix_ms: spot.as_of_unix_ms(),
            expiry_unix_ms,
            time_to_expiry_years,
            spot_price: spot.price(),
            futures_price,
            basis_per_base,
            relative_basis,
            simple_annualized_basis,
            continuously_compounded_basis,
        })
    }
}

/// The caller labels evidence and assumptions explicitly. An announced rate
/// may still change before payment; no source variant guarantees future carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FundingRateSource {
    Realized,
    Announced,
    Forecast,
}

/// A signed fractional rate per stated reference period. Positive means
/// longs pay shorts. The rate is not an APR or percentage-point value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FundingRate {
    rate: f64,
    reference_period_ms: u64,
    source: FundingRateSource,
    as_of_unix_ms: u64,
}

impl FundingRate {
    pub fn new(rate: f64, reference_period_ms: u64, source: FundingRateSource, as_of_unix_ms: u64) -> Result<Self, CryptoError> {
        finite("funding rate", rate)?;
        if reference_period_ms == 0 {
            return Err(CryptoError::Invalid("funding reference period must be positive"));
        }
        Ok(Self { rate, reference_period_ms, source, as_of_unix_ms })
    }

    pub fn rate(self) -> f64 {
        self.rate
    }

    pub fn reference_period_ms(self) -> u64 {
        self.reference_period_ms
    }

    pub fn source(self) -> FundingRateSource {
        self.source
    }

    pub fn as_of_unix_ms(self) -> u64 {
        self.as_of_unix_ms
    }

    /// Full-period payment to the position holder, in settlement currency.
    /// `-signed_notional * rate`: positive long funding is a cash outflow.
    /// The adapter supplies the venue-prescribed notional price and event
    /// eligibility; this method does not implement caps, schedules, or holds.
    pub fn payment(self, contract: &ContractSpec, signed_contracts: f64, notional_price: f64) -> Result<Money, CryptoError> {
        if contract.kind() != ContractKind::Perpetual {
            return Err(CryptoError::Invalid("funding requires a perpetual contract"));
        }
        let notional = contract.settlement_notional(signed_contracts, notional_price)?;
        Money::new(checked("funding payment", -notional.amount() * self.rate)?, notional.currency().clone())
    }

    /// Simple time-proportional accrual with CONSTANT rate and notional price.
    /// This is an explicit scenario model, not a universal exchange rule.
    /// Discrete payments use `payment`; changing continuous inputs require
    /// piecewise integration. No compounding or reinvestment is assumed.
    pub fn accrue_constant(self, contract: &ContractSpec, signed_contracts: f64, notional_price: f64, elapsed_ms: u64) -> Result<Money, CryptoError> {
        let payment = self.payment(contract, signed_contracts, notional_price)?;
        let fraction = elapsed_ms as f64 / self.reference_period_ms as f64;
        Money::new(checked("constant funding accrual", payment.amount() * fraction)?, payment.currency().clone())
    }
}

fn matching_pair(expected: &AssetPair, actual: &AssetPair) -> Result<(), CryptoError> {
    if expected == actual { Ok(()) } else { Err(CryptoError::PairMismatch { expected: expected.clone(), actual: actual.clone() }) }
}

fn matching_time(expected: u64, actual: u64) -> Result<(), CryptoError> {
    if expected == actual { Ok(()) } else { Err(CryptoError::TimestampMismatch { expected, actual }) }
}

fn horizon_years(valuation: u64, expiry: u64) -> Result<f64, CryptoError> {
    let elapsed = expiry.checked_sub(valuation).filter(|&n| n > 0).ok_or(CryptoError::Expired { expiry, valuation })?;
    Ok(elapsed as f64 / MILLIS_PER_YEAR)
}

fn curve_time(reference: Date, timestamp_ms: u64) -> Result<f64, CryptoError> {
    let days = i32::try_from(timestamp_ms / MILLIS_PER_DAY).map_err(|_| CryptoError::Invalid("timestamp exceeds supported date range"))?;
    let valuation = Date::from_unix_days(days)?;
    if valuation < reference {
        return Err(CryptoError::BeforeCurveReference { valuation, reference });
    }
    Ok(f64::from(valuation - reference) / 365.0 + (timestamp_ms % MILLIS_PER_DAY) as f64 / MILLIS_PER_YEAR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, ContractKind};
    use approx::assert_abs_diff_eq;

    fn pair(quote: &str) -> AssetPair {
        AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new(quote).expect("asset")).expect("pair")
    }

    fn date() -> Date {
        Date::from_ymd(2026, 12, 19).expect("date")
    }

    fn now() -> u64 {
        u64::try_from(date().unix_days()).expect("post-epoch") * MILLIS_PER_DAY
    }

    fn spec(kind: ContractKind, payoff: Payoff, multiplier: f64) -> ContractSpec {
        ContractSpec::new("paper:BTCUSD", 2, pair("USD"), kind, payoff, multiplier).expect("contract")
    }

    fn perpetual(payoff: Payoff, multiplier: f64) -> ContractSpec {
        spec(ContractKind::Perpetual, payoff, multiplier)
    }

    fn rate(rate: f64) -> FundingRate {
        FundingRate::new(rate, 8 * 3_600_000, FundingRateSource::Forecast, now()).expect("funding")
    }

    #[test]
    fn spot_value_and_conversion_round_trip() {
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let usd = spot.value(-0.5).expect("value");
        assert_abs_diff_eq!(usd.amount(), -30_000.0, epsilon = 1e-12);
        assert_eq!(usd.currency().code(), "USD");
        let btc = spot.convert(&usd).expect("convert");
        assert_eq!(btc.currency().code(), "BTC");
        assert_abs_diff_eq!(btc.amount(), -0.5, epsilon = 1e-12);
        assert_abs_diff_eq!(spot.convert(&btc).expect("convert").amount(), usd.amount(), epsilon = 1e-12);
    }

    #[test]
    fn stablecoins_need_an_explicit_conversion_quote() {
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let usdc = Money::new(100.0, Asset::new("USDC").expect("asset")).expect("amount");
        assert!(matches!(spot.convert(&usdc), Err(CryptoError::CurrencyNotInPair { .. })));
        let peg = SpotQuote::new(AssetPair::new(usdc.currency().clone(), pair("USD").quote().clone()).expect("pair"), 0.97, now()).expect("quote");
        assert_abs_diff_eq!(peg.convert(&usdc).expect("convert").amount(), 97.0, epsilon = 1e-12);
    }

    #[test]
    fn bad_spot_inputs_and_overflow_are_rejected() {
        for price in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(SpotQuote::new(pair("USD"), price, now()).is_err());
        }
        let spot = SpotQuote::new(pair("USD"), f64::MAX, now()).expect("spot");
        assert!(spot.value(2.0).is_err());
        assert!(spot.value(f64::NAN).is_err());
        assert!(spot.convert(&Money::new(2.0, pair("USD").base().clone()).expect("money")).is_err());
    }

    #[test]
    fn inverse_pnl_converts_to_quote_currency_explicitly() {
        let contract = perpetual(Payoff::Inverse, 10.0);
        let pnl = contract.pnl(100.0, 10_000.0, 12_000.0).expect("P&L");
        let spot = SpotQuote::new(pair("USD"), 12_000.0, now()).expect("spot");
        assert_abs_diff_eq!(spot.convert(&pnl).expect("USD P&L").amount(), 200.0, epsilon = 1e-10);
    }

    #[test]
    fn forward_benchmark_uses_discount_ratio_in_the_correct_direction() {
        let expiry = now() + 365 * MILLIS_PER_DAY;
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let carry = CarryFactors::new(pair("USD"), now(), expiry, (-0.02_f64).exp(), (-0.05_f64).exp()).expect("carry");
        assert_abs_diff_eq!(carry.forward_price(&spot).expect("forward"), 60_000.0 * 0.03_f64.exp(), epsilon = 1e-9);
        let flat = CarryFactors::new(pair("USD"), now(), expiry, 1.0, 1.0).expect("carry");
        assert_abs_diff_eq!(flat.forward_price(&spot).expect("forward"), 60_000.0, epsilon = 1e-12);
    }

    #[test]
    fn carry_reuses_existing_curves_with_intraday_expiry() {
        let horizon = date().add_years(2).expect("horizon");
        let base = DiscountCurve::flat(date(), 0.02, horizon).expect("curve");
        let quote = DiscountCurve::flat(date(), 0.05, horizon).expect("curve");
        let as_of = now() + 12 * 3_600_000;
        let expiry = as_of + 3_600_000;
        let carry = CarryFactors::from_curves(pair("USD"), as_of, expiry, &base, &quote).expect("carry");
        let spot = SpotQuote::new(pair("USD"), 60_000.0, as_of).expect("spot");
        assert_abs_diff_eq!(carry.forward_price(&spot).expect("forward"), 60_000.0 * (0.03_f64 / (365.0 * 24.0)).exp(), epsilon = 1e-9);
    }

    #[test]
    fn carry_removes_time_before_valuation() {
        let horizon = date().add_years(2).expect("horizon");
        let base = DiscountCurve::flat(date(), -0.01, horizon).expect("curve");
        let quote = DiscountCurve::flat(date(), 0.04, horizon).expect("curve");
        let as_of = now() + 100 * MILLIS_PER_DAY;
        let expiry = as_of + 30 * MILLIS_PER_DAY;
        let carry = CarryFactors::from_curves(pair("USD"), as_of, expiry, &base, &quote).expect("carry");
        let spot = SpotQuote::new(pair("USD"), 60_000.0, as_of).expect("spot");
        assert_abs_diff_eq!(carry.forward_price(&spot).expect("forward"), 60_000.0 * (0.05_f64 * 30.0 / 365.0).exp(), epsilon = 1e-9);
    }

    #[test]
    fn curve_dates_and_supported_ranges_are_checked() {
        let horizon = date().add_years(2).expect("horizon");
        let base = DiscountCurve::flat(date(), 0.02, horizon).expect("curve");
        let other = DiscountCurve::flat(date().checked_add_days(1).expect("date"), 0.04, horizon).expect("curve");
        assert!(matches!(CarryFactors::from_curves(pair("USD"), now(), now() + MILLIS_PER_DAY, &base, &other), Err(CryptoError::CurveReference { .. })));
        assert!(matches!(
            CarryFactors::from_curves(pair("USD"), now() - 1, now() + MILLIS_PER_DAY, &base, &base),
            Err(CryptoError::BeforeCurveReference { .. })
        ));
        assert!(CarryFactors::from_curves(pair("USD"), u64::MAX - 1, u64::MAX, &base, &base).is_err());
    }

    #[test]
    fn bad_discount_factors_horizons_and_forward_overflow_are_rejected() {
        for discount in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(CarryFactors::new(pair("USD"), now(), now() + 1, discount, 1.0).is_err());
            assert!(CarryFactors::new(pair("USD"), now(), now() + 1, 1.0, discount).is_err());
        }
        for expiry in [now() - 1, now()] {
            assert!(matches!(CarryFactors::new(pair("USD"), now(), expiry, 1.0, 1.0), Err(CryptoError::Expired { .. })));
        }
        let carry = CarryFactors::new(pair("USD"), now(), now() + 1, f64::MAX, 1.0).expect("carry");
        assert!(carry.forward_price(&SpotQuote::new(pair("USD"), 2.0, now()).expect("spot")).is_err());
        let tiny = CarryFactors::new(pair("USD"), now(), now() + 1, f64::MIN_POSITIVE, f64::MAX).expect("carry");
        assert!(tiny.forward_price(&SpotQuote::new(pair("USD"), 1.0, now()).expect("spot")).is_err());
    }

    #[test]
    fn carry_rejects_mixed_pair_and_quote_time() {
        let carry = CarryFactors::new(pair("USD"), now(), now() + 1, 1.0, 1.0).expect("carry");
        let wrong_pair = SpotQuote::new(pair("USDC"), 60_000.0, now()).expect("spot");
        let wrong_time = SpotQuote::new(pair("USD"), 60_000.0, now() + 1).expect("spot");
        assert!(matches!(carry.forward_price(&wrong_pair), Err(CryptoError::PairMismatch { .. })));
        assert!(matches!(carry.forward_price(&wrong_time), Err(CryptoError::TimestampMismatch { .. })));
    }

    #[test]
    fn basis_report_has_units_annualization_and_specification_identity() {
        let expiry = now() + 365 * MILLIS_PER_DAY / 4;
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: expiry }, Payoff::Linear, 0.1);
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let report = BasisReport::from_quotes(&spot, &future, 61_500.0, now()).expect("basis");
        assert_eq!(report.instrument_id, "paper:BTCUSD");
        assert_eq!(report.specification_version, 2);
        assert_eq!(report.expiry_unix_ms, expiry);
        assert_abs_diff_eq!(report.basis_per_base, 1_500.0, epsilon = 1e-12);
        assert_abs_diff_eq!(report.relative_basis, 0.025, epsilon = 1e-12);
        assert_abs_diff_eq!(report.simple_annualized_basis, 0.1, epsilon = 1e-12);
        assert_abs_diff_eq!(report.continuously_compounded_basis, 1.025_f64.ln() * 4.0, epsilon = 1e-12);
    }

    #[test]
    fn inverse_basis_remains_an_observed_quoted_price_spread() {
        let expiry = now() + 365 * MILLIS_PER_DAY;
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: expiry }, Payoff::Inverse, 10.0);
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let report = BasisReport::from_quotes(&spot, &future, 57_000.0, now()).expect("basis");
        assert_eq!(report.payoff, Payoff::Inverse);
        assert_abs_diff_eq!(report.simple_annualized_basis, -0.05, epsilon = 1e-12);
    }

    #[test]
    fn small_basis_keeps_precision_at_intraday_expiry() {
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: now() + 3_600_000 }, Payoff::Linear, 1.0);
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let report = BasisReport::from_quotes(&spot, &future, 60_000.01, now()).expect("basis");
        // 60-digit Decimal oracle, using the exact binary64 input values.
        let expected = 0.001_459_999_878_630_788;
        assert_abs_diff_eq!(report.continuously_compounded_basis, expected, epsilon = 1e-15);
    }

    #[test]
    fn linear_cash_and_carry_reference_balances_at_financing_benchmark() {
        let expiry = now() + 365 * MILLIS_PER_DAY / 4;
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: expiry }, Payoff::Linear, 0.1);
        let spot = SpotQuote::new(pair("USD"), 60_000.0, now()).expect("spot");
        let carry = CarryFactors::new(pair("USD"), now(), expiry, 1.0, 1.0 / 1.025).expect("carry");
        let futures_price = carry.forward_price(&spot).expect("forward benchmark");
        let report = BasisReport::from_quotes(&spot, &future, futures_price, now()).expect("basis");
        // One BTC held against ten short 0.1-BTC linear contracts. Zero base
        // yield, no costs, no interim margin cashflows, deterministic finance.
        let exit_spot = 58_000.0;
        let spot_pnl = exit_spot - spot.price();
        let futures_pnl = future.pnl(-10.0, futures_price, exit_spot).expect("P&L");
        let financing_cost = spot.price() / carry.quote_discount() - spot.price();
        assert_abs_diff_eq!(spot_pnl + futures_pnl.amount(), report.basis_per_base, epsilon = 1e-10);
        assert_abs_diff_eq!(spot_pnl + futures_pnl.amount() - financing_cost, 0.0, epsilon = 1e-10);
    }

    #[test]
    fn eth_linear_perpetual_uses_its_own_multiplier_and_funding() {
        let eth_usdc = AssetPair::new(Asset::new("ETH").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair");
        let contract = ContractSpec::new("paper:ETHUSDC:perpetual", 1, eth_usdc, ContractKind::Perpetual, Payoff::Linear, 0.01).expect("contract");
        let pnl = contract.pnl(50.0, 3_000.0, 3_200.0).expect("P&L");
        assert_eq!(pnl.currency().code(), "USDC");
        assert_abs_diff_eq!(pnl.amount(), 100.0, epsilon = 1e-12);
        let funding = rate(0.001).payment(&contract, 50.0, 3_200.0).expect("payment");
        assert_eq!(funding.currency().code(), "USDC");
        assert_abs_diff_eq!(funding.amount(), -1.6, epsilon = 1e-12);
    }

    #[test]
    fn basis_rejects_perpetuals_expiry_and_invalid_quotes() {
        let spot = SpotQuote::new(pair("USD"), 100.0, now()).expect("spot");
        assert!(BasisReport::from_quotes(&spot, &perpetual(Payoff::Linear, 1.0), 100.0, now()).is_err());
        for expiry in [now() - 1, now()] {
            let future = spec(ContractKind::DatedFuture { expiry_unix_ms: expiry }, Payoff::Linear, 1.0);
            assert!(matches!(BasisReport::from_quotes(&spot, &future, 100.0, now()), Err(CryptoError::Expired { .. })));
        }
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: now() + 1 }, Payoff::Linear, 1.0);
        for price in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(BasisReport::from_quotes(&spot, &future, price, now()).is_err());
        }
        let tiny = SpotQuote::new(pair("USD"), f64::MIN_POSITIVE, now()).expect("spot");
        assert!(BasisReport::from_quotes(&tiny, &future, f64::MAX, now()).is_err());
    }

    #[test]
    fn basis_rejects_mismatched_inputs() {
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: now() + MILLIS_PER_DAY }, Payoff::Linear, 1.0);
        let spot = SpotQuote::new(pair("USD"), 100.0, now()).expect("spot");
        let other = SpotQuote::new(pair("USDC"), 100.0, now()).expect("spot");
        assert!(matches!(BasisReport::from_quotes(&spot, &future, 100.0, now() - 1), Err(CryptoError::TimestampMismatch { .. })));
        assert!(matches!(BasisReport::from_quotes(&other, &future, 100.0, now()), Err(CryptoError::PairMismatch { .. })));
    }

    #[test]
    fn funding_long_short_and_rate_signs_are_explicit() {
        let contract = perpetual(Payoff::Linear, 0.1);
        let positive = rate(0.001);
        assert_abs_diff_eq!(positive.payment(&contract, 2.0, 50_000.0).expect("payment").amount(), -10.0, epsilon = 1e-12);
        assert_abs_diff_eq!(positive.payment(&contract, -2.0, 50_000.0).expect("payment").amount(), 10.0, epsilon = 1e-12);
        assert_abs_diff_eq!(rate(-0.001).payment(&contract, 2.0, 50_000.0).expect("payment").amount(), 10.0, epsilon = 1e-12);
        assert_eq!(positive.source(), FundingRateSource::Forecast);
        assert_eq!(positive.as_of_unix_ms(), now());
        assert_abs_diff_eq!(rate(0.0).payment(&contract, 2.0, 50_000.0).expect("payment").amount(), 0.0);
    }

    #[test]
    fn inverse_funding_is_paid_in_base_currency() {
        let payment = rate(0.001).payment(&perpetual(Payoff::Inverse, 10.0), 100.0, 50_000.0).expect("payment");
        assert_eq!(payment.currency().code(), "BTC");
        assert_abs_diff_eq!(payment.amount(), -0.00002, epsilon = 1e-14);
    }

    #[test]
    fn constant_accrual_uses_the_explicit_period() {
        let contract = perpetual(Payoff::Linear, 0.1);
        let eight_hour = rate(0.001);
        assert_abs_diff_eq!(eight_hour.accrue_constant(&contract, 2.0, 50_000.0, 3_600_000).expect("accrual").amount(), -1.25, epsilon = 1e-12);
        assert_abs_diff_eq!(eight_hour.accrue_constant(&contract, 2.0, 50_000.0, 0).expect("accrual").amount(), 0.0);
        let one_hour = FundingRate::new(0.001, 3_600_000, FundingRateSource::Announced, now()).expect("rate");
        assert_abs_diff_eq!(one_hour.accrue_constant(&contract, 2.0, 50_000.0, 3_600_000).expect("accrual").amount(), -10.0, epsilon = 1e-12);
        let half = eight_hour.accrue_constant(&contract, 2.0, 50_000.0, 4 * 3_600_000).expect("accrual");
        assert_abs_diff_eq!(2.0 * half.amount(), eight_hour.payment(&contract, 2.0, 50_000.0).expect("payment").amount(), epsilon = 1e-12);
    }

    #[test]
    fn invalid_funding_and_wrong_product_are_rejected() {
        assert!(FundingRate::new(0.001, 0, FundingRateSource::Realized, now()).is_err());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(FundingRate::new(bad, 1, FundingRateSource::Realized, now()).is_err());
        }
        let future = spec(ContractKind::DatedFuture { expiry_unix_ms: now() + 1 }, Payoff::Linear, 1.0);
        assert!(rate(0.001).payment(&future, 1.0, 100.0).is_err());
        let contract = perpetual(Payoff::Linear, 1.0);
        assert!(rate(f64::MAX).payment(&contract, 1.0, 100.0).is_err());
        assert!(rate(0.001).payment(&contract, f64::NAN, 100.0).is_err());
        assert!(rate(0.001).payment(&contract, 1.0, 0.0).is_err());
    }
}

use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const YEAR: u64 = 365 * 86_400_000;

fn curve(currency: &str, convention: RateConvention, nodes: &[(u64, f64)]) -> Result<FinancingCurve, CryptoError> {
    FinancingCurve::new(
        "paper:financing:v1",
        Asset::new(currency)?,
        NOW,
        convention,
        nodes.iter().map(|&(offset, annual_rate)| RateNode { maturity_unix_ms: NOW + offset, annual_rate }).collect(),
    )
}

#[test]
fn simple_zero_rates_and_continuous_rates_have_distinct_units() {
    let principal = Money::new(1_000.0, Asset::new("USD").expect("asset")).expect("money");
    let simple = curve("USD", RateConvention::Simple, &[(YEAR / 4, 0.12)]).expect("curve");
    assert_abs_diff_eq!(simple.discount(NOW, NOW + YEAR / 4).expect("DF"), 1.0 / 1.03, epsilon = 1e-14);
    assert_abs_diff_eq!(simple.interest(&principal, NOW, NOW + YEAR / 4).expect("interest").amount(), 30.0, epsilon = 1e-12);
    let continuous = curve("USD", RateConvention::Continuous, &[(YEAR, 0.1)]).expect("curve");
    assert_abs_diff_eq!(continuous.accumulation(NOW, NOW + YEAR).expect("growth"), 1.105_170_918_075_648, epsilon = 1e-14);
    assert_eq!(simple.convention(), RateConvention::Simple);
    assert_eq!(simple.nodes().len(), 1);
}

#[test]
fn log_discount_interpolation_and_forward_ratios_are_consistent() {
    let c = curve("BTC", RateConvention::Simple, &[(YEAR / 4, 0.08), (YEAR / 2, 0.10)]).expect("curve");
    let quarter = NOW + YEAR / 4;
    let half = NOW + YEAR / 2;
    let middle = NOW + 3 * YEAR / 8;
    assert_abs_diff_eq!(c.discount(NOW, middle).expect("DF"), 1.0 / (1.02_f64 * 1.05).sqrt(), epsilon = 1e-14);
    assert_abs_diff_eq!(c.discount(quarter, half).expect("forward DF"), 1.02 / 1.05, epsilon = 1e-14);
    assert_abs_diff_eq!(c.discount(NOW, quarter).expect("DF") * c.discount(quarter, half).expect("DF"), c.discount(NOW, half).expect("DF"), epsilon = 1e-14);
    assert_abs_diff_eq!(c.accumulation(quarter, half).expect("growth"), 1.05 / 1.02, epsilon = 1e-14);
    assert_abs_diff_eq!(c.discount(middle, middle).expect("zero interval"), 1.0, epsilon = 0.0);
}

#[test]
fn negative_and_tiny_rates_retain_valid_economics() {
    let principal = Money::new(1_000.0, Asset::new("USD").expect("asset")).expect("money");
    let negative = curve("USD", RateConvention::Simple, &[(YEAR, -0.01)]).expect("curve");
    assert_abs_diff_eq!(negative.interest(&principal, NOW, NOW + YEAR).expect("interest").amount(), -10.0, epsilon = 1e-12);
    assert!(negative.discount(NOW, NOW + YEAR).expect("DF") > 1.0);
    let tiny = curve("USD", RateConvention::Continuous, &[(YEAR, 1e-12)]).expect("curve");
    assert_abs_diff_eq!(tiny.interest(&principal, NOW, NOW + YEAR).expect("interest").amount(), 1.000_000_000_000_5e-9, epsilon = 1e-22);
    assert!(curve("USD", RateConvention::Simple, &[(YEAR, -1.0)]).is_err());
    assert!(curve("USD", RateConvention::Simple, &[(YEAR, -1.01)]).is_err());
}

#[test]
fn short_intervals_keep_integer_timestamp_precision() {
    let start = u64::MAX - 1_000;
    let rate = 0.1 * YEAR as f64 / 400.0;
    let c = FinancingCurve::new(
        "paper:intraday",
        Asset::new("USD").expect("asset"),
        start,
        RateConvention::Continuous,
        vec![RateNode { maturity_unix_ms: start + 400, annual_rate: rate }],
    )
    .expect("curve");
    assert_abs_diff_eq!(c.discount(start, start + 200).expect("DF"), 0.951_229_424_500_714, epsilon = 1e-14);
}

#[test]
fn malformed_curves_queries_and_unrepresentable_factors_fail() {
    for nodes in [vec![], vec![(0, 0.1)], vec![(YEAR, 0.1), (YEAR, 0.2)], vec![(YEAR, 0.1), (YEAR / 2, 0.2)]] {
        assert!(curve("USD", RateConvention::Simple, &nodes).is_err());
    }
    for rate in [f64::NAN, f64::INFINITY, f64::MAX, -f64::MAX, 1_000.0, -1_000.0] {
        assert!(curve("USD", RateConvention::Continuous, &[(YEAR, rate)]).is_err());
    }
    let c = curve("USD", RateConvention::Continuous, &[(YEAR, 0.1)]).expect("curve");
    for (start, end) in [(NOW - 1, NOW), (NOW + 1, NOW), (NOW, NOW + YEAR + 1)] {
        assert!(c.discount(start, end).is_err());
    }
    for id in ["", "bad id", "bad\n"] {
        assert!(FinancingCurve::new(id, c.currency().clone(), NOW, c.convention(), c.nodes().to_vec()).is_err());
    }
}

#[test]
fn finite_node_factors_do_not_allow_unrepresentable_interval_factors() {
    let c = curve("USD", RateConvention::Continuous, &[(YEAR / 4, 2_800.0), (YEAR / 2, -1_400.0)]).expect("finite node factors");
    let principal = Money::new(1.0, c.currency().clone()).expect("money");
    assert!(c.discount(NOW + YEAR / 4, NOW + YEAR / 2).is_err());
    assert!(c.accumulation(NOW + YEAR / 4, NOW + YEAR / 2).is_err());
    assert!(c.interest(&principal, NOW + YEAR / 4, NOW + YEAR / 2).is_err());
}

#[test]
fn interest_requires_explicit_currency_nonnegative_principal_and_finite_result() {
    let c = curve("USD", RateConvention::Continuous, &[(YEAR, 2.0)]).expect("curve");
    for (amount, currency) in [(1.0, "USDC"), (-1.0, "USD"), (f64::MAX, "USD")] {
        let principal = Money::new(amount, Asset::new(currency).expect("asset")).expect("money");
        assert!(c.interest(&principal, NOW, NOW + YEAR).is_err());
    }
    let zero = Money::new(0.0, c.currency().clone()).expect("money");
    assert_abs_diff_eq!(c.interest(&zero, NOW, NOW + YEAR).expect("interest").amount(), 0.0, epsilon = 0.0);
}

#[test]
fn carry_selects_base_lending_and_quote_borrowing_at_the_same_snapshot() {
    let base = curve("BTC", RateConvention::Continuous, &[(YEAR / 4, 0.02)]).expect("curve");
    let quote = curve("USD", RateConvention::Continuous, &[(YEAR / 4, 0.08)]).expect("curve");
    let pair = AssetPair::new(base.currency().clone(), quote.currency().clone()).expect("pair");
    let spot = SpotQuote::new(pair, 60_000.0, NOW).expect("spot");
    let carry = financed_carry(&spot, NOW + YEAR / 4, &base, &quote).expect("carry");
    assert_abs_diff_eq!(carry.forward_price(&spot).expect("forward"), 60_906.783_876_943_14, epsilon = 1e-8);
    assert!(financed_carry(&spot, NOW + YEAR / 4, &quote, &base).is_err());
    assert!(financed_carry(&spot, NOW + YEAR, &base, &quote).is_err());
    let later = SpotQuote::new(spot.pair().clone(), spot.price(), NOW + 1).expect("spot");
    assert!(financed_carry(&later, NOW + YEAR / 4, &base, &quote).is_err());
}

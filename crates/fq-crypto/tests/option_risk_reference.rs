use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const YEAR: u64 = 365 * 86_400_000;

fn fixture(kind: OptionType, settlement: OptionSettlement) -> (OptionMarket, EuropeanOption) {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    let expiry = NOW + YEAR / 2;
    let carry = CarryFactors::new(pair.clone(), NOW, expiry, (-0.02_f64 * 0.5).exp(), (-0.05_f64 * 0.5).exp()).expect("carry");
    let market = OptionMarket::new(SpotQuote::new(pair.clone(), 100.0, NOW).expect("spot"), carry).expect("market");
    let option = EuropeanOption::new("paper:risk", 3, pair, kind, 105.0, expiry, 0.5).expect("option").with_settlement(settlement);
    (market, option)
}

#[test]
fn call_and_put_match_independent_garman_kohlhagen_values() {
    // Independently evaluated using spot-form equations and Python math.erfc,
    // not FerrumQuant's Black implementation. Quantity 3 * multiplier 0.5.
    for (kind, pv, theta, base_rho, quote_rho) in [
        (OptionType::Call, 22.904_686_873_348_41, -26.233_442_281_568_557, -41.040_099_032_185_77, 29.587_755_595_511_556),
        (OptionType::Put, 28.008_522_955_435_59, -21.523_026_225_592_94, 33.213_638_499_001_84, -47.217_899_976_719_636),
    ] {
        let (market, option) = fixture(kind, OptionSettlement::Quote);
        let risk = market.risk(&option, 0.6, 3.0).expect("risk");
        assert_abs_diff_eq!(risk.valuation.quote_value.amount(), pv, epsilon = 1e-10);
        assert_abs_diff_eq!(risk.quote_carry_greeks.theta_per_year, theta, epsilon = 1e-10);
        assert_abs_diff_eq!(risk.quote_carry_greeks.base_rho, base_rho, epsilon = 1e-10);
        assert_abs_diff_eq!(risk.quote_carry_greeks.quote_rho, quote_rho, epsilon = 1e-10);
        assert_abs_diff_eq!(risk.base_zero_rate, 0.02, epsilon = 1e-14);
        assert_abs_diff_eq!(risk.quote_zero_rate, 0.05, epsilon = 1e-14);
        assert_eq!(risk.valuation.specification_version, 3);
        assert_eq!(risk.model_version, 1);
        assert_eq!(risk.pair, *option.pair());
        assert_eq!(risk.quote_carry_greeks, risk.settlement_carry_greeks);
    }
}

#[test]
fn native_risk_and_display_units_are_explicit() {
    let (market, option) = fixture(OptionType::Call, OptionSettlement::Base);
    let risk = market.risk(&option, 0.6, 3.0).expect("risk");
    let quote = risk.quote_carry_greeks;
    let coin = risk.settlement_carry_greeks;
    assert_eq!(risk.valuation.settlement_value.currency().code(), "BTC");
    assert_abs_diff_eq!(coin.theta_per_year, quote.theta_per_year / 100.0, epsilon = 1e-14);
    assert_abs_diff_eq!(coin.base_rho, quote.base_rho / 100.0, epsilon = 1e-14);
    assert_abs_diff_eq!(coin.quote_rho, quote.quote_rho / 100.0, epsilon = 1e-14);
    assert_abs_diff_eq!(quote.theta_per_day(), quote.theta_per_year / 365.0, epsilon = 1e-14);
    assert_abs_diff_eq!(quote.base_rho_per_bp(), quote.base_rho / 10_000.0, epsilon = 1e-14);
    assert_abs_diff_eq!(quote.quote_rho_per_bp(), quote.quote_rho / 10_000.0, epsilon = 1e-14);
}

#[test]
fn put_call_parity_extends_to_theta_and_both_rhos() {
    let (market, call) = fixture(OptionType::Call, OptionSettlement::Quote);
    let (_, put) = fixture(OptionType::Put, OptionSettlement::Quote);
    let c = market.risk(&call, 0.6, 3.0).expect("call").quote_carry_greeks;
    let p = market.risk(&put, 0.6, 3.0).expect("put").quote_carry_greeks;
    let prepaid_spot = 1.5 * 100.0 * (-0.01_f64).exp();
    let discounted_strike = 1.5 * 105.0 * (-0.025_f64).exp();
    assert_abs_diff_eq!(c.base_rho - p.base_rho, -0.5 * prepaid_spot, epsilon = 1e-10);
    assert_abs_diff_eq!(c.quote_rho - p.quote_rho, 0.5 * discounted_strike, epsilon = 1e-10);
    assert_abs_diff_eq!(c.theta_per_year - p.theta_per_year, 0.02 * prepaid_spot - 0.05 * discounted_strike, epsilon = 1e-10);
}

#[test]
fn short_and_zero_positions_scale_every_carry_sensitivity() {
    let (market, option) = fixture(OptionType::Put, OptionSettlement::Base);
    let long = market.risk(&option, 0.6, 1.0).expect("long");
    let short = market.risk(&option, 0.6, -2.0).expect("short");
    let flat = market.risk(&option, 0.6, 0.0).expect("flat");
    for (a, b, zero) in [
        (long.quote_carry_greeks, short.quote_carry_greeks, flat.quote_carry_greeks),
        (long.settlement_carry_greeks, short.settlement_carry_greeks, flat.settlement_carry_greeks),
    ] {
        assert_abs_diff_eq!(b.theta_per_year, -2.0 * a.theta_per_year, epsilon = 1e-12);
        assert_abs_diff_eq!(b.base_rho, -2.0 * a.base_rho, epsilon = 1e-12);
        assert_abs_diff_eq!(b.quote_rho, -2.0 * a.quote_rho, epsilon = 1e-12);
        assert_abs_diff_eq!(zero.theta_per_year, 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(zero.base_rho, 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(zero.quote_rho, 0.0, epsilon = 0.0);
    }
}

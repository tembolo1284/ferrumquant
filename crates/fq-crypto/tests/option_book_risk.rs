use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const YEAR: u64 = 365 * 86_400_000;
const Q: u64 = NOW + YEAR / 4;
const H: u64 = NOW + YEAR / 2;

fn fixture() -> (VolSurface, Vec<SurfacePosition>) {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    let markets = MarketStrip::new(
        SpotQuote::new(pair.clone(), 100.0, NOW).expect("spot"),
        vec![ForwardQuote { expiry_unix_ms: Q, forward: 100.0, quote_discount: 1.0 }, ForwardQuote { expiry_unix_ms: H, forward: 100.0, quote_discount: 1.0 }],
    )
    .expect("markets");
    let surface = VolSurface::new(
        markets,
        vec![0.8, 1.0, 1.2],
        vec![SurfaceSlice { expiry_unix_ms: Q, volatilities: vec![0.4; 3] }, SurfaceSlice { expiry_unix_ms: H, volatilities: vec![0.4; 3] }],
        5.0,
    )
    .expect("surface");
    let call = EuropeanOption::new("paper:call:H", 2, pair.clone(), OptionType::Call, 100.0, H, 0.5).expect("call").with_settlement(OptionSettlement::Base);
    let put = EuropeanOption::new("paper:put:Q", 1, pair, OptionType::Put, 100.0, Q, 1.0).expect("put");
    (surface, vec![SurfacePosition::new(call, 2.0).expect("long call"), SurfacePosition::new(put, -1.0).expect("short put")])
}

#[test]
fn multi_expiry_book_matches_independent_atm_prices_and_preserves_native_units() {
    let (surface, positions) = fixture();
    let risk = risk_option_book(&surface, &positions).expect("book risk");
    assert_abs_diff_eq!(risk.quote_value.amount(), 11.246_291_601_828_49 - 7.965_567_455_405_804, epsilon = 1e-9);
    assert_eq!(risk.quote_value.currency().code(), "USD");
    assert_eq!(risk.legs[0].valuation.settlement_value.currency().code(), "BTC");
    assert_eq!(risk.legs[1].valuation.settlement_value.currency().code(), "USD");
    assert_eq!(risk.legs[0].valuation.instrument_id, "paper:call:H");
    assert_eq!(risk.legs[0].valuation.specification_version, 2);
    assert_eq!(risk.expiries.iter().map(|b| b.expiry_unix_ms).collect::<Vec<_>>(), vec![Q, H]);
    assert_abs_diff_eq!(risk.expiries[0].quote_value.amount(), -7.965_567_455_405_804, epsilon = 1e-9);
    assert_abs_diff_eq!(risk.expiries[1].quote_value.amount(), 11.246_291_601_828_49, epsilon = 1e-9);
    let old = value_option_book(&surface, &positions).expect("existing book value");
    assert_eq!(risk.quote_value, old.quote_value);
    assert_eq!(risk.quote_spot_greeks, old.quote_spot_greeks);
    assert_eq!(risk.as_of_unix_ms, NOW);
    assert_eq!(risk.model_version, 1);
}

#[test]
fn expiry_risk_reconciles_to_quote_totals() {
    let (surface, positions) = fixture();
    let risk = risk_option_book(&surface, &positions).expect("risk");
    let sum = |extract: fn(&ExpiryRisk) -> f64| risk.expiries.iter().map(extract).sum::<f64>();
    assert_abs_diff_eq!(risk.quote_value.amount(), sum(|b| b.quote_value.amount()), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.quote_spot_greeks.delta, sum(|b| b.quote_spot_greeks.delta), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.quote_spot_greeks.gamma, sum(|b| b.quote_spot_greeks.gamma), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.quote_spot_greeks.vega, sum(|b| b.quote_spot_greeks.vega), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.quote_carry_greeks.theta_per_year, sum(|b| b.quote_carry_greeks.theta_per_year), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.quote_carry_greeks.base_rho, sum(|b| b.quote_carry_greeks.base_rho), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.quote_carry_greeks.quote_rho, sum(|b| b.quote_carry_greeks.quote_rho), epsilon = 1e-12);
}

#[test]
fn empty_books_and_offsetting_contracts_have_zero_risk() {
    let (surface, positions) = fixture();
    let empty = risk_option_book(&surface, &[]).expect("empty");
    assert!(empty.expiries.is_empty() && empty.legs.is_empty());
    assert_abs_diff_eq!(empty.quote_value.amount(), 0.0, epsilon = 0.0);
    assert_eq!(empty.quote_carry_greeks, CarryGreeks::default());
    let long = positions[0].clone();
    let short = SurfacePosition::new(long.option().clone(), -long.signed_contracts()).expect("short");
    let offset = risk_option_book(&surface, &[long, short]).expect("offset");
    assert_abs_diff_eq!(offset.quote_value.amount(), 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(offset.quote_spot_greeks.vega, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(offset.quote_carry_greeks.theta_per_year, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(offset.quote_carry_greeks.base_rho, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(offset.quote_carry_greeks.quote_rho, 0.0, epsilon = 1e-12);
}

#[test]
fn book_evaluation_is_repeatable_and_aggregate_overflow_fails() {
    let (surface, positions) = fixture();
    let before = surface.clone();
    let risk = risk_option_book(&surface, &positions).expect("risk");
    assert_eq!(risk, risk_option_book(&surface, &positions).expect("repeat"));
    assert_eq!(surface, before);
    let large = SurfacePosition::new(positions[0].option().clone(), 2e306).expect("large position");
    assert!(risk_option_book(&surface, std::slice::from_ref(&large)).is_ok());
    assert!(risk_option_book(&surface, &vec![large; 10]).is_err());
}

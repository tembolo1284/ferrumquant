use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const Q: u64 = NOW + 365 * 86_400_000 / 4;
const H: u64 = NOW + 365 * 86_400_000 / 2;

fn fixture() -> (VolSurface, Vec<SurfacePosition>) {
    let pair = AssetPair::new(Asset::new("ETH").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair");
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
    let option = EuropeanOption::new("paper:ETH:call", 1, pair, OptionType::Call, 100.0, H, 1.0).expect("option");
    (surface, vec![SurfacePosition::new(option, 1.0).expect("position")])
}

#[test]
fn scenarios_are_independent_repeatable_and_leave_base_unchanged() {
    let (surface, positions) = fixture();
    let before = surface.clone();
    let scenarios = [
        Scenario::new("flat", 1.0, 0.0, 0.0).expect("scenario"),
        Scenario::new("up", 1.05, 0.0, 0.0).expect("scenario"),
        Scenario::new("down", 0.95, 0.0, 0.0).expect("scenario"),
    ];
    let results = run_scenarios(&surface, &positions, &scenarios).expect("scenarios");
    assert_abs_diff_eq!(results[0].quote_pnl.amount(), 0.0, epsilon = 1e-12);
    assert!(results[1].quote_pnl.amount() > 0.0);
    assert!(results[2].quote_pnl.amount() < 0.0);
    assert_eq!(results[1].quote_pnl.currency().code(), "USDC");
    assert_eq!(results, run_scenarios(&surface, &positions, &scenarios).expect("repeat"));
    assert_eq!(surface, before);
}

#[test]
fn volatility_and_quote_rate_shocks_have_explicit_units() {
    let (surface, positions) = fixture();
    let scenarios = [Scenario::new("vol_up", 1.0, 0.0, 0.01).expect("scenario"), Scenario::new("rates_up", 1.0, 0.01, 0.0).expect("scenario")];
    let result = run_scenarios(&surface, &positions, &scenarios).expect("scenarios");
    assert!(result[0].quote_pnl.amount() > 0.0);
    assert!(result[1].quote_pnl.amount() > 0.0);
    let market = scenarios[1].apply(&surface).expect("shock");
    assert_abs_diff_eq!(market.markets().spot().price(), 100.0, epsilon = 1e-12);
}

#[test]
fn duplicate_names_bad_inputs_and_outside_shocks_fail() {
    let (surface, positions) = fixture();
    let flat = Scenario::new("same", 1.0, 0.0, 0.0).expect("scenario");
    assert!(run_scenarios(&surface, &positions, &[flat.clone(), flat]).is_err());
    assert!(Scenario::new("bad name", 1.0, 0.0, 0.0).is_err());
    for spot in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(Scenario::new("bad", spot, 0.0, 0.0).is_err());
    }
    let outside = Scenario::new("outside", 2.0, 0.0, 0.0).expect("scenario");
    assert!(run_scenarios(&surface, &positions, &[outside]).is_err());
    let negative = Scenario::new("negative_vol", 1.0, 0.0, -0.5).expect("scenario");
    assert!(run_scenarios(&surface, &positions, &[negative]).is_err());
    let overflow = Scenario::new("overflow", 1.0, f64::MAX, 0.0).expect("scenario");
    assert!(overflow.apply(&surface).is_err());
}

#[test]
fn new_analytical_types_are_send_sync() {
    fn shareable<T: Send + Sync>() {}
    shareable::<MarketStrip>();
    shareable::<VolSurface>();
    shareable::<SurfacePosition>();
    shareable::<SurfaceBookValue>();
    shareable::<Scenario>();
}

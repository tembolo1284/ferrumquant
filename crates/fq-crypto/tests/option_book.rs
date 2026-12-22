use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const Q: u64 = NOW + 365 * 86_400_000 / 4;
const H: u64 = NOW + 365 * 86_400_000 / 2;

fn surface() -> VolSurface {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    let markets = MarketStrip::new(
        SpotQuote::new(pair, 100.0, NOW).expect("spot"),
        vec![ForwardQuote { expiry_unix_ms: Q, forward: 100.0, quote_discount: 1.0 }, ForwardQuote { expiry_unix_ms: H, forward: 100.0, quote_discount: 1.0 }],
    )
    .expect("markets");
    VolSurface::new(
        markets,
        vec![0.8, 1.0, 1.2],
        vec![SurfaceSlice { expiry_unix_ms: Q, volatilities: vec![0.4; 3] }, SurfaceSlice { expiry_unix_ms: H, volatilities: vec![0.4; 3] }],
        5.0,
    )
    .expect("surface")
}

fn option(surface: &VolSurface, expiry: u64, strike: f64) -> EuropeanOption {
    EuropeanOption::new(format!("paper:{expiry}:call"), 2, surface.markets().spot().pair().clone(), OptionType::Call, strike, expiry, 1.0).expect("option")
}

#[test]
fn mixed_expiry_and_settlement_book_has_one_quote_valuation() {
    let surface = surface();
    let positions = [
        SurfacePosition::new(option(&surface, Q, 100.0), 1.0).expect("position"),
        SurfacePosition::new(option(&surface, H, 100.0).with_settlement(OptionSettlement::Base), 2.0).expect("position"),
    ];
    let value = value_option_book(&surface, &positions).expect("book");
    assert_abs_diff_eq!(value.quote_value.amount(), 7.965_567_455_405_798 + 2.0 * 11.246_291_601_828_49, epsilon = 1e-9);
    assert_eq!(value.quote_value.currency().code(), "USD");
    assert_eq!(value.legs.len(), 2);
    assert_eq!(value.legs[0].expiry_unix_ms, Q);
    assert_eq!(value.legs[1].expiry_unix_ms, H);
    assert_eq!(value.legs[1].settlement_value.currency().code(), "BTC");
}

#[test]
fn empty_and_offsetting_books_are_zero() {
    let surface = surface();
    assert_abs_diff_eq!(value_option_book(&surface, &[]).expect("empty").quote_value.amount(), 0.0);
    let option = option(&surface, Q, 100.0);
    let positions = [SurfacePosition::new(option.clone(), 3.0).expect("long"), SurfacePosition::new(option, -3.0).expect("short")];
    let value = value_option_book(&surface, &positions).expect("book");
    assert_abs_diff_eq!(value.quote_value.amount(), 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(value.quote_spot_greeks.delta, 0.0, epsilon = 1e-12);
}

#[test]
fn unsupported_book_legs_are_rejected() {
    let surface = surface();
    for (expiry, strike) in [(H + 1, 100.0), (Q, 150.0)] {
        let position = SurfacePosition::new(option(&surface, expiry, strike), 1.0).expect("position");
        assert!(value_option_book(&surface, &[position]).is_err());
    }
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair");
    let wrong = EuropeanOption::new("wrong:quote", 1, pair, OptionType::Call, 100.0, Q, 1.0).expect("option");
    assert!(value_option_book(&surface, &[SurfacePosition::new(wrong, 1.0).expect("position")]).is_err());
    assert!(SurfacePosition::new(option(&surface, Q, 100.0), f64::NAN).is_err());
}

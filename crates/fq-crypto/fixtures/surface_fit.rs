use fq_crypto::*;
#[path = "smooth_smile.rs"]
mod reference;
pub use reference::basis;
pub const GRID: [f64; 3] = [0.8, 1.0, 1.2];

pub fn chains() -> Result<[OptionChain; 2], OptionError> {
    let (old, far) = reference::sample()?;
    let now = old.window.as_of_unix_ms();
    let near = now + 365 * 86_400_000 / 2;
    let spot = &old.spot_observation;
    let pair = spot.pair();
    let q =
        PriceObservation::new("6m", 1, pair.clone(), QuoteInstrument::Forward { expiry_unix_ms: near }, BidAsk::new(125.0, 125.0)?, "synthetic", spot.times())?;
    let f = fit_forward_snapshot("term", old.window, spot.clone(), &[q, old.lines[0].observation.clone()], &old.quote_anchor)?;
    // Independent normal CDF, half year, DF=sqrt(0.8), weights (0.40,0.15,0.45).
    let mut quotes = Vec::new();
    for (k, p) in [
        (90.0, 1.344945029891474),
        (105.0, 3.92525236231543),
        (117.5, 8.131011039297427),
        (125.0, 11.656342558099304),
        (132.5, 9.169674616920698),
        (145.0, 6.278366163615262),
        (160.0, 4.195492543518053),
    ] {
        let id = format!("6m-{k}");
        let kind = if k < 125.0 { OptionType::Put } else { OptionType::Call };
        let o = EuropeanOption::new(id.clone(), 7, pair.clone(), kind, k, near, 0.25)?;
        let usd = |x| Money::new(x, pair.quote().clone());
        let obs = OptionQuote { instrument_id: id, bid: usd(p - 0.1)?, ask: usd(p + 0.1)?, ..far[0].1.clone() };
        quotes.push((o, obs));
    }
    let build = |q: &[_]| calibrate_option_chain(&f, q, ZeroBidPolicy::Reject, 3.0);
    Ok([build(&quotes)?, build(&far)?])
}

pub fn inputs(c: &[OptionChain; 2]) -> [SurfaceInput<'_>; 2] {
    c.each_ref().map(|chain| SurfaceInput::new(chain, basis()))
}

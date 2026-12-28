use fq_crypto::*;
#[path = "../fixtures/smooth_smile.rs"]
mod data;
fn main() -> Result<(), OptionError> {
    let (f, q) = data::sample()?;
    let chain = calibrate_option_chain(&f, &q, ZeroBidPolicy::Reject, 3.0)?;
    let s = fit_smooth_smile(&chain, data::basis())?;
    let v = s.with_wings(WingPolicy::MixtureTo(50.0), WingPolicy::MixtureTo(180.0))?;
    for k in [50.0, 70.0, 115.0, 140.0, 180.0] {
        println!("Synthetic {:?} K={k} call={:.6} USD/BTC IV={:.8}", v.region(k)?, v.call_price(k)?.amount(), v.volatility(k)?);
    }
    Ok(())
}

use fq_crypto::*;
#[path = "../fixtures/smooth_smile.rs"]
mod data;
fn main() -> Result<(), OptionError> {
    let (fit, quotes) = data::sample()?;
    let chain = calibrate_option_chain(&fit, &quotes, ZeroBidPolicy::Reject, 3.0)?;
    let s = fit_smooth_smile(&chain, data::basis())?;
    let [a, b, c] = s.weights();
    let misses = s.residuals().iter().filter(|r| r.outside > 0.0).count();
    println!("Synthetic BTC/USD weights {a:.6} {b:.6} {c:.6} scaled RMS {:.8} misses {misses}", s.scaled_rms());
    let linear = chain.mid.smile.ok_or(OptionError::Invalid("missing reference smile"))?;
    println!("K=115 smooth {:.6} linear {:.6} USD/BTC IV {:.8}", s.call_price(115.0)?.amount(), linear.call_price(115.0)?.amount(), s.volatility(115.0)?);
    Ok(())
}

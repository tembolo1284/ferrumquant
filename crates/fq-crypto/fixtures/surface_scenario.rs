use fq_crypto::*;
#[path = "premium_risk.rs"]
mod risk;
pub use risk::{GRID, book, bump, chains, inputs};
pub fn usd(x: f64) -> Result<Money, CryptoError> {
    Money::new(x, Asset::new("USD")?)
}
pub fn premium(id: &str, x: f64) -> Result<SurfaceMove, CryptoError> {
    let b = bump(id, x.abs())?;
    Ok(SurfaceMove::Premium { instrument_id: b.instrument_id, specification_version: b.specification_version, shift: usd(x)? })
}
pub fn moves(c: &[OptionChain; 2]) -> Result<Vec<SurfaceMove>, CryptoError> {
    Ok(vec![
        SurfaceMove::SpotShift(usd(4.0)?),
        SurfaceMove::Forward { instrument_id: "6m".into(), specification_version: 1, multiplier: 1.001 },
        SurfaceMove::QuoteRate { maturity_unix_ms: c[1].market.carry().expiry_unix_ms(), shift: 0.001 },
        premium("6m-125", 0.05)?,
        premium("ref-100", -0.04)?,
    ])
}

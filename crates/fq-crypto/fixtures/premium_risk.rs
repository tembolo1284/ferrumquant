use fq_crypto::*;
#[path = "surface_fit.rs"]
mod surface;
pub use surface::{GRID, chains, inputs};

pub fn book(c: &[OptionChain; 2]) -> Result<[SurfacePosition; 2], OptionError> {
    Ok([
        SurfacePosition::new(c[0].rows[3].option.clone().with_settlement(OptionSettlement::Base), -4.0)?,
        SurfacePosition::new(c[1].rows[3].option.clone(), 4.0)?,
    ])
}

pub fn bump(id: &str, h: f64) -> Result<PremiumBump, CryptoError> {
    Ok(PremiumBump { instrument_id: id.into(), specification_version: 7, quote_per_base: Money::new(h, Asset::new("USD")?)? })
}

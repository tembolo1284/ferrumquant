use fq_crypto::*;
#[path = "../fixtures/surface_scenario.rs"]
mod data;
use data::*;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let c = chains()?;
    for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
        let fit = fit_option_surface(&inputs(&c), &GRID, mode)?;
        let r = run_surface_scenario(&fit, &book(&c)?, &moves(&c)?)?;
        let a = r.attribution?;
        println!(
            "{mode:?} joint {:.8} interaction {:.8} retranslation {:.8} USD",
            r.quote_pnl.amount(),
            a.interaction.amount(),
            r.legs[0].retranslation.amount()
        );
    }
    Ok(())
}

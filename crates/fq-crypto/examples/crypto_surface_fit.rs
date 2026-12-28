use fq_crypto::*;
#[path = "../fixtures/surface_fit.rs"]
mod data;
fn main() -> Result<(), SurfaceFitError> {
    let chains = data::chains()?;
    for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
        let fit = fit_option_surface(&data::inputs(&chains), &data::GRID, mode)?;
        let [a, b, c] = fit.rows()[0].smile.weights();
        let gap = fit.rows()[1].nodes[1].calendar_gap.ok_or(OptionError::Invalid("missing calendar gap"))?;
        println!("Synthetic {mode:?} near weights {a:.6} {b:.6} {c:.6} ATM gap {gap:.8}");
    }
    Ok(())
}

use fq_crypto::*;
#[path = "../fixtures/premium_risk.rs"]
mod data;
use data::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let c = chains()?;
    let h = 0.05;
    for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
        let fit = fit_option_surface(&inputs(&c), &GRID, mode)?;
        let r = risk_option_premiums(&fit, &book(&c)?, &[bump("6m-125", h)?])?;
        let b = &r.buckets[0];
        let far = (b.up.leg_quote_pnl[1].amount() - b.down.leg_quote_pnl[1].amount()) / (2.0 * h);
        println!("{mode:?} slope {:.8} far {far:.8} up USD {:.8} near BTC {:.10}", b.quote_slope, b.up.quote_pnl.amount(), b.up.leg_settlement_pnl[0].amount());
    }
    Ok(())
}

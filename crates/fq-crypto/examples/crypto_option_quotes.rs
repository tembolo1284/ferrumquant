use fq_crypto::*;
#[path = "../fixtures/option_quote.rs"]
mod data;

fn main() -> Result<(), OptionError> {
    let (fit, option, quote) = data::fixture()?;
    for cap in [3.0, 0.9] {
        let r = calibrate_option_quote(&fit, &option, &quote, ZeroBidPolicy::Reject, cap)?;
        println!("Synthetic {} v{} cap={cap} USD/contract bounds [{}, {})", quote.instrument_id, quote.specification_version, r.lower, r.upper);
        for (side, p) in [("bid", r.bid), ("mid", r.mid), ("ask", r.ask)] {
            println!("{side} {:.10} USD/contract {:?}", p.quote_per_contract, p.outcome);
        }
    }
    Ok(())
}

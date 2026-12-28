use fq_crypto::*;
#[path = "../fixtures/option_chain.rs"]
mod data;

fn main() -> Result<(), OptionError> {
    let (fit, quotes) = data::chain()?;
    let r = calibrate_option_chain(&fit, &quotes, ZeroBidPolicy::Reject, 3.0)?;
    println!("Synthetic BTC/USD chain, forward {}", r.market.forward());
    for p in &r.parity {
        println!("K={} parity residual [{:.4}, {:.4}] USD/BTC", p.strike, p.low, p.high);
    }
    for i in &r.selected {
        let row = &r.rows[*i];
        println!("{} midpoint {:?}", row.option.instrument_id(), row.mid.outcome);
    }
    let smile = r.mid.smile.ok_or(OptionError::Invalid("missing fixture smile"))?;
    println!("K=115 call {:.6} USD/BTC", smile.call_price(115.0)?.amount());
    Ok(())
}

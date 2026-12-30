use crate::data::{AGE, Error, chains, normalized, upper_median};
use fq_crypto::*;

pub struct Fold {
    pub training: Vec<OptionChain>,
    pub forward: f64,
    pub target: (EuropeanOption, OptionQuote),
}

pub fn omit(cut: u64, ticks: &[InverseTick], index: usize) -> Result<Fold, Error> {
    let t = ticks.get(index).ok_or("missing target")?;
    let o = &t.option;
    let end = o.expiry_unix_ms();
    let recv = t.received_us.ok_or("missing receipt")?;
    if t.source_us == 0
        || t.source_us > recv
        || recv > cut
        || cut - t.source_us > AGE
        || o.pair().quote().code() != "USD"
        || o.settlement() != OptionSettlement::Base
        || o.specification_version() != 1
        || o.base_units_per_contract().to_bits() != 1.0_f64.to_bits()
        || ticks.iter().any(|r| r.option.pair() != o.pair())
    {
        return Err("bad holdout clock or contract".into());
    }
    let train: Vec<_> = ticks.iter().filter(|r| r.option.expiry_unix_ms() != end || r.option.strike().to_bits() != o.strike().to_bits()).cloned().collect();
    let training = chains(cut, &train)?;
    let forward = upper_median(train.iter().filter(|r| r.option.expiry_unix_ms() == end).map(|r| r.forward).collect())?;
    let target = normalized(t, forward, training[0].market.spot().pair())?;
    Ok(Fold { training, forward, target })
}

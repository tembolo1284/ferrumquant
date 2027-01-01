//! Synthetic cash requirements of two different short futures.
use fq_crypto::*;

fn main() -> Result<(), CryptoError> {
    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let t = 1_800_000_000_000;
    let spot = SpotQuote::new(pair.clone(), 90_000.0, t + 21)?;
    for (style, mult, fx) in [(Payoff::Linear, 0.5, None), (Payoff::Inverse, 50_000.0, Some(&spot))] {
        let c = ContractSpec::new(format!("paper:{style:?}"), 1, pair.clone(), ContractKind::DatedFuture { expiry_unix_ms: t + 20 }, style, mult)?;
        let mark = |sequence, dt, price| SettlementMark {
            contract: c.clone(),
            source_id: "paper".into(),
            sequence,
            effective_unix_ms: t + dt,
            available_unix_ms: t + dt + 1,
            price,
        };
        let events = [MarginEvent { mark: mark(1, 10, 125_000.0), due_unix_ms: t + 11 }, MarginEvent { mark: mark(2, 20, 80_000.0), due_unix_ms: t + 22 }];
        let r = variation_margin(&c, "paper", -2.0, &mark(0, 0, 100_000.0), &events, t + 21, fx)?;
        let q = r.net_quote_at_cutoff.ok_or(CryptoError::Invalid("missing translation"))?;
        println!(
            "vm-v1 {style:?} {} due={:.4} later={:.4} net={:.4} peak={:.4} USD={:.2}",
            r.net_native.currency(),
            r.due_by_cutoff.amount(),
            r.due_later.amount(),
            r.net_native.amount(),
            r.peak_shortfall.amount(),
            q.amount()
        );
    }
    Ok(())
}

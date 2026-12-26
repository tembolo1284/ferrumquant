//! Pinned synthetic inputs; no market data or execution requests are made.
use fq_crypto::*;
use std::collections::BTreeMap;

#[derive(Debug)]
struct Row {
    days: u64,
    prices: BidAsk,
    quote_rate: f64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    let csv = include_str!("../fixtures/crypto_forward_quotes.csv");
    let mut lines = csv.lines();
    if lines.next() != Some("base,quote,days,bid,ask,quote_zero_rate") {
        return Err("unexpected fixture header".into());
    }
    let mut pairs: BTreeMap<(Asset, Asset), Vec<Row>> = BTreeMap::new();
    for line in lines {
        let fields: Vec<_> = line.split(',').collect();
        if fields.len() != 6 {
            return Err("unexpected fixture column count".into());
        }
        pairs.entry((Asset::new(fields[0])?, Asset::new(fields[1])?)).or_default().push(Row {
            days: fields[2].parse()?,
            prices: BidAsk::new(fields[3].parse()?, fields[4].parse()?)?,
            quote_rate: fields[5].parse()?,
        });
    }
    println!("SYNTHETIC ANCHORED FORWARD INPUTS; FUTURES USED AS EXPLICIT PROXIES");
    for ((base, quote), rows) in pairs {
        let pair = AssetPair::new(base, quote)?;
        let first = rows.first().ok_or("missing spot")?;
        if first.days != 0 || rows.len() < 2 {
            return Err("fixture requires spot then dated observations".into());
        }
        let observe = |id, instrument, prices| {
            PriceObservation::new(
                id,
                1,
                pair.clone(),
                instrument,
                prices,
                "synthetic:batch07:v1",
                ObservationTimes { source_unix_ms: now - 1_000, received_unix_ms: now - 500 },
            )
        };
        let spot = observe(format!("paper:{pair}:spot"), QuoteInstrument::Spot, first.prices)?;
        let mut dated = Vec::new();
        let mut nodes = Vec::new();
        for row in &rows[1..] {
            if row.quote_rate.to_bits() != first.quote_rate.to_bits() {
                return Err("fixture changed its flat quote-rate assumption".into());
            }
            let expiry = now.checked_add(row.days.checked_mul(day).ok_or("tenor overflow")?).ok_or("expiry overflow")?;
            dated.push(observe(format!("paper:{pair}:{}d", row.days), QuoteInstrument::DatedFutureProxy { expiry_unix_ms: expiry }, row.prices)?);
            nodes.push(RateNode { maturity_unix_ms: expiry, annual_rate: row.quote_rate });
        }
        let anchor = FinancingCurve::new(format!("paper:{}:discount:v1", pair.quote()), pair.quote().clone(), now, RateConvention::Continuous, nodes)?;
        let fit = fit_forward_snapshot(format!("paper:{pair}:fit:v1"), QuoteWindow::new(now, 2_000, 1_000), spot, &dated, &anchor)?;
        println!("\n{pair}: explicit quote anchor {}", fit.quote_anchor.curve_id());
        println!("Days    Fitted mid    Carry bid/mid/ask %        Implied base rate %    Residual");
        for row in &fit.lines {
            println!(
                "{:>4.0}  {:>12.6}   {:>7.3}/{:>7.3}/{:>7.3}   {:>18.5}   {:+.3e}",
                row.time_to_expiry_years * 365.0,
                row.reconstructed_forward,
                100.0 * row.annualized_log_carry_bid,
                100.0 * row.annualized_log_carry,
                100.0 * row.annualized_log_carry_ask,
                100.0 * row.implied_base_zero_rate,
                row.midpoint_residual
            );
        }
    }
    Ok(())
}

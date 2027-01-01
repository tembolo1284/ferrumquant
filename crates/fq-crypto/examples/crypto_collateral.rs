//! Synthetic assumptions for one offline USD requirement.
use fq_crypto::*;

fn main() -> Result<(), CryptoError> {
    let usd = Asset::new("USD")?;
    let mut lots = Vec::new();
    let mut terms = Vec::new();
    for (code, n, bid, h, s, d) in [("USD", 1000.0, 1.0, 0, 0, 0), ("BTC", 0.1, 100_000.0, 2000, 4000, 2500), ("USDC", 1000.0, 0.98, 200, 1000, 1000)] {
        let asset = Asset::new(code)?;
        let spot = if asset == usd {
            None
        } else {
            Some(PriceObservation::new(
                format!("{code}-USD"),
                1,
                AssetPair::new(asset.clone(), usd.clone())?,
                QuoteInstrument::Spot,
                BidAsk::new(bid, bid + 0.01)?,
                "fixture",
                ObservationTimes { source_unix_ms: 98, received_unix_ms: 99 },
            )?)
        };
        lots.push(CollateralLot { lot_id: code.into(), quantity: Money::new(n, asset.clone())? });
        terms.push(CollateralTerms { asset, spot, haircut_bps: h, stressed_haircut_bps: s, price_drop_bps: d });
    }
    let r = collateral_coverage(&Money::new(9000.0, usd)?, &lots, &terms, "fixture", QuoteWindow::new(100, 2, 1))?;
    for (label, x) in [("base", r.base), ("stress", r.stressed)] {
        println!(
            "collateral-v1 {label} USD gross={:.2} haircut={:.2} adjusted={:.2} surplus={:.2} shortfall={:.2}",
            x.gross.amount(),
            x.haircut.amount(),
            x.adjusted.amount(),
            x.surplus.amount(),
            x.shortfall.amount()
        );
    }
    Ok(())
}

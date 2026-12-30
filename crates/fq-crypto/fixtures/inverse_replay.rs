use fq_crypto::*;
use std::collections::BTreeMap;
pub const SAMPLE: &str = include_str!("inverse_v1.txt");
pub const AGE: u64 = 10_000_000;
pub type Error = Box<dyn std::error::Error>;

pub fn parse(s: &str) -> Result<(u64, InverseTick), Error> {
    let p: Vec<_> = s.split_whitespace().collect();
    if p.len() != 13 {
        return Err("expected 13 columns".into());
    }
    let id: Vec<_> = p[1].split('-').collect();
    if id.len() != 4 || !matches!(id[0], "BTC" | "ETH") || id[2] != p[5] {
        return Err("inverse symbol mismatch".into());
    }
    let end: u64 = p[4].parse()?;
    let (y, m, d) = fq_core::time::Date::from_unix_days((end / 86_400_000).try_into()?)?.ymd();
    let mon = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"][m as usize - 1];
    if !(2000..2100).contains(&y) || id[1] != format!("{d}{mon}{:02}", y % 100) || end % 86_400_000 != 28_800_000 {
        return Err("inverse expiry mismatch".into());
    }
    let kind = match id[3] {
        "C" => OptionType::Call,
        "P" => OptionType::Put,
        _ => return Err("invalid kind".into()),
    };
    let pair = AssetPair::new(Asset::new(id[0])?, Asset::new("USD")?)?;
    let option = EuropeanOption::new(p[1], 1, pair, kind, p[5].parse()?, end, 1.0)?.with_settlement(OptionSettlement::Base);
    let received_us = if p[3] == "-" { None } else { Some(p[3].parse()?) };
    Ok((
        p[0].parse()?,
        InverseTick {
            option,
            source_us: p[2].parse()?,
            received_us,
            forward: p[6].parse()?,
            coin: [p[7].parse()?, p[8].parse()?, p[9].parse()?],
            iv_percent: [p[10].parse()?, p[11].parse()?, p[12].parse()?],
        },
    ))
}

pub fn upper_median(mut fs: Vec<f64>) -> Result<f64, Error> {
    fs.sort_by(f64::total_cmp);
    fs.get(fs.len() / 2).copied().ok_or("empty forward sample".into())
}

pub fn normalized(r: &InverseTick, f: f64, pair: &AssetPair) -> Result<(EuropeanOption, OptionQuote), Error> {
    let base = pair.base();
    let end = r.option.expiry_unix_ms();
    let id = format!("norm-{}", r.option.instrument_id());
    let o = EuropeanOption::new(&id, 1, pair.clone(), r.option.kind(), r.option.strike() / f, end, 1.0)?.with_settlement(OptionSettlement::Base);
    let times = ObservationTimes { source_unix_ms: r.source_us / 1000, received_unix_ms: r.received_us.ok_or("receipt")? / 1000 };
    let q = OptionQuote {
        instrument_id: id,
        specification_version: 1,
        source_id: "inverse-v1".into(),
        times,
        unit: PremiumUnit::PerBaseUnit,
        bid: Money::new(r.coin[0], base.clone())?,
        ask: Money::new(r.coin[2], base.clone())?,
    };
    Ok((o, q))
}

// Research coordinates only. Unit spot, forward and discount, strike K/F.
// No measured index level or USD discount curve is inferred.
pub fn chains(cut: u64, rows: &[InverseTick]) -> Result<Vec<OptionChain>, Error> {
    let first = rows.first().ok_or("empty sample")?;
    let base = first.option.pair().base();
    let mut groups: BTreeMap<u64, Vec<&InverseTick>> = BTreeMap::new();
    if cut % 1000 != 0 {
        return Err("cutoff must align to milliseconds".into());
    }
    for r in rows {
        if r.option.pair() != first.option.pair() || r.received_us.is_none() {
            return Err("mixed pairs or missing receipt".into());
        }
        check_inverse_iv(r, cut, AGE)?;
        groups.entry(r.option.expiry_unix_ms()).or_default().push(r);
    }
    let now = cut / 1000;
    let pair = AssetPair::new(base.clone(), Asset::new("UNIT")?)?;
    let clock = ObservationTimes { source_unix_ms: now, received_unix_ms: now };
    let unit = |id: &str, kind| PriceObservation::new(id, 1, pair.clone(), kind, BidAsk::new(1.0, 1.0)?, "normalized", clock);
    let mut dates = Vec::new();
    let mut nodes = Vec::new();
    for &t in groups.keys() {
        dates.push(unit(&format!("f-{t}"), QuoteInstrument::Forward { expiry_unix_ms: t })?);
        nodes.push(RateNode { maturity_unix_ms: t, annual_rate: 0.0 });
    }
    let curve = FinancingCurve::new("unit", pair.quote().clone(), now, RateConvention::Simple, nodes)?;
    let cal = fit_forward_snapshot("normalized", QuoteWindow::new(now, AGE / 1000, AGE / 1000), unit("s", QuoteInstrument::Spot)?, &dates, &curve)?;
    let mut out = Vec::new();
    for g in groups.into_values() {
        let f = upper_median(g.iter().map(|r| r.forward).collect())?;
        let mut quotes = Vec::new();
        for r in g {
            if (r.forward / f - 1.0).abs() > 0.001 {
                return Err("forward dispersion above 10bp".into());
            }
            quotes.push(normalized(r, f, &pair)?);
        }
        out.push(calibrate_option_chain(&cal, &quotes, ZeroBidPolicy::Reject, 5.0)?);
    }
    Ok(out)
}

pub fn fit(rows: &[OptionChain], mode: SurfaceWeights) -> Result<SurfaceFit, SurfaceFitError> {
    fit_option_surface(&training(rows), &GRID, mode)
}

pub const GRID: [f64; 3] = [0.95, 1.0, 1.05];
pub fn training(rows: &[OptionChain]) -> Vec<SurfaceInput<'_>> {
    let basis = SmileBasis { core_vol: 0.25, wide_vol: 0.90, shift: 0.12, floor: 0.0001 };
    rows.iter().map(|c| SurfaceInput::new(c, basis)).collect()
}

pub fn probe(f: &SurfaceFit) -> Result<(String, f64), Error> {
    let c = f.rows()[0].smile.chain();
    let distance = |r: &ChainRow| (r.option.strike() - 1.0).abs();
    let o = &c.rows.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))).ok_or("no strikes")?.option;
    let atm = EuropeanOption::new("unit-atm", 1, o.pair().clone(), OptionType::Call, 1.0, o.expiry_unix_ms(), 1.0)?;
    let id = o.instrument_id().to_string();
    let b = PremiumBump { instrument_id: id.clone(), specification_version: 1, quote_per_base: Money::new(1e-6, o.pair().quote().clone())? };
    let r = risk_option_premiums(f, &[SurfacePosition::new(atm, 1.0)?], &[b])?;
    Ok((id, r.buckets[0].quote_slope))
}

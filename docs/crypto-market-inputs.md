# Crypto market inputs and anchored forward extraction

`PriceObservation` retains instrument ID/version, pair, kind, bid/ask, source ID
and source/receive timestamps. It is an analytical input, not an order or risk
approval. Asset codes remain distinct: USD, USDC, EUR and other currencies have
no implicit parity or conversion route.

`QuoteWindow` uses a supplied UTC Unix millisecond snapshot clock. Inputs require
source <= received <= snapshot, independently bounded source and receive ages,
and future expiries for dated observations. Normalize clocks upstream. Future,
stale, crossed, nonpositive and nonfinite inputs are rejected, never clamped or
silently dropped. Accepted historical inputs do not acquire live freshness.
Source IDs identify caller evidence; they do not authenticate a feed or establish
executable size, reliable marks, completeness or synchronized execution prices.

`fit_forward_snapshot` requires spot, strictly increasing dated maturities and
an explicit quote-currency `FinancingCurve` at the same valuation as-of. It takes
midpoints and extracts exact forward nodes. The resulting `MarketStrip` retains
the existing bounded log-forward/log-discount interpolation. No extrapolation,
curve optimizer, bid/ask weighting or smooth volatility calibration is added.

At each maturity, ACT/365F uses intraday fractions:

```text
DF_base = (F_mid / S_mid) * DF_quote
rq      = -ln(DF_quote) / T
rb      = -ln(DF_base) / T
carry   = ln(F_mid / S_mid) / T = rq - rb
```

Observed spot/forward prices identify a rate differential. They cannot identify
both financing curves independently. Changing the supplied quote anchor changes
the implied base factor while leaving fitted forwards unchanged. The implied
base rate is a pricing coordinate, not a borrowing/lending offer. The full
anchor and original observations remain in the report for reproduction.

Snapshot as-of is the valuation clock, not a claim that every input was observed
then. Original observation times remain visible. Quote-anchor construction and
availability, credit/default, liquidity, collateral, fees and funding assumptions
remain separate. Reports use f64 analytics; exact accounting stays outside.

`ForwardFitLine` reports midpoint reconstruction/residual, implied factors/rates,
and log-carry bounds using F_bid/S_ask and F_ask/S_bid. These price-ratio bounds
exclude costs and do not prove an executable arbitrage. A small midpoint residual
only confirms node reconstruction. It is not a goodness-of-fit test, a global
arbitrage guarantee or a validation of the supplied anchor.

`Forward` and `DatedFutureProxy` are distinct input labels, preserved per line.
Using a future as a forward proxy is an explicit deterministic approximation;
variation margin, settlement basis, collateral funding and futures/forward
convexity need separate models. No perpetual-funding forecast is inferred here.

The pinned CSV fixture and `crypto_market_fit` example cover BTC/USD, ETH/USDC
and SOL/EUR with synthetic prices and explicit quote-rate assumptions. The EUR
denomination prepares common conventions for later crypto/FX work; this batch
adds no FX routing, multileg proposal, risk approval or execution capability.

Run `bash scripts/check_crypto.sh`. Tests cover price/timestamp boundaries,
anchor identifiability, currency/as-of/coverage mismatches, proxy labels,
reconstruction, bid/ask bounds, overflow, repeatability and option integration.

Next depth: real-market adapters and reference datasets, smooth options-surface
calibration, curve-quote sensitivities, margin/collateral and settlement lifecycle.
Crypto swaps and selected exotics follow those foundations. cuPricer remains an
optional numerical accelerator; these deterministic input operations need no GPU.

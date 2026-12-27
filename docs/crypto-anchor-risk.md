# Quote-anchor zero-rate risk

`quote_anchor_risk` complements the observed-price buckets from Batch 08.
It bumps each supplied quote-currency financing zero rate, reconstructs the
anchor in its original `Simple` or `Continuous` convention, refits the forward
snapshot and reprices one European option. Spot, dated bid/ask prices, IV,
expiry, as-of and signed contract quantity remain fixed. Implied base factors
adjust to keep the observed forward prices unchanged.

The report retains the original calibration and option, base valuation, bump
size, original zero-rate nodes, represented up/down rates and both valuations.
`AnchorRateBucket.node_index` follows the original curve order. Parallel
scenarios retain all synthetic rates and their full option revaluations.
The public calibration is rebuilt and compared before any sensitivity is used.
Original price evidence and timestamps are preserved rather than refreshed.

## Units and signs

The bump is an absolute annual rate fraction: `0.0001` is one basis point.
Delta is PV per +1.0 annual fractional zero rate. Gamma is PV per squared
rate fraction. For a rate move h, the second-order term is gamma*h*h/2.
`quote_pv01` and `settlement_pv01` are signed linear estimates for a +1 bp move:
delta * 0.0001, denominated in the corresponding PV currency. They are not a
positive-loss DV01 convention. A long positive-PV option normally has negative
PV01 here. Exact bumped PVs are retained separately from linear estimates.

Both directions use actual represented node-rate steps. With left/right steps
a/b and corresponding PVs V-/V+, the same unequal-step finite differences as
the price buckets are used. A positive finite bump is required; it need not be
less than one. Each shifted curve must retain positive, finite accumulation
and discount factors. Rounded-away steps, numerical overflow and invalid
simple accumulations fail without one-sided fallback or partial results.
Bump selection, truncation error and cancellation remain numerical concerns.

For native base settlement, spot is fixed, so rate derivatives scale from
quote PV by 1/spot. No FX route or stablecoin parity is inferred. USD, USDC,
EUR and the underlying coins remain separate denominations.

## Follow the existing discount sampling model

The fit samples the anchor discount factors at the dated forward-input
maturities. `MarketStrip` then interpolates log discount factors between those
samples to the option maturity. The risk follows that same path; it does not
replace the option DF with a direct query of the anchor at option expiry.
Consequently, an anchor node can have zero sensitivity when none of the forward
samples depend on it, even if the option expires exactly at that anchor node.
The implicit as-of DF=1 participates in anchor interpolation before its first
node. There is no maturity extrapolation.

If a node has effective log-DF weight alpha, maturity T and rate r, fixed-forward
PV V has these reference derivatives:

```text
Continuous: delta = -alpha*T*V
            gamma = (alpha*T)^2*V
Simple:     d = T/(1+r*T)
            delta = -alpha*d*V
            gamma = alpha*(alpha+1)*d^2*V
```

Own bucket gammas do not include cross-node gamma. Parallel scenarios are full
revaluations rather than sums of bucket quadratic estimates. For continuous
rates, a uniform +h shift produces V_new = V*exp(-h*option_time) under this
sampling/interpolation model, up to floating-point error.

## Scope

These are same-time, fixed-observed-forward, fixed-IV model sensitivities.
The existing frozen-carry rate shocks allow the forward to change and answer a
different question. Neither convention is an exchange perpetual funding shock.
The nodes are supplied zero rates, not calibrated deposit/swap/par-instrument
quotes. There is no credit/utilization model, curve bootstrap, smile refit,
collateral movement, ledger posting, hedge quantity rounding or risk approval.
The calculation allocates and refits per bucket and is intended for analytics.

`crypto_anchor_risk` demonstrates both conventions for BTC/USD, ETH/USDC and
SOL/EUR with synthetic inputs. Tests include independent discount/payoff
derivatives, interpolation weights, parallel cross-node effects, unused nodes,
negative rates, invalid curves, signed quantities and native units.
Run `bash scripts/check_crypto.sh` for the full crypto validation.

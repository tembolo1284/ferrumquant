# European crypto options

This batch adds European call/put economics, one-contract implied volatility,
delta/gamma/vega, single-expiry smiles, and quote-currency portfolio aggregation.
Existing spot, futures, funding, and carry interfaces remain available.

`EuropeanOption` identifies a pair, strike, exact UTC expiry, specification version,
and base units per contract. `OptionSettlement::Quote` pays intrinsic in quote;
`Base` pays the same intrinsic divided by the expiry fixing in base currency.
Premiums and fees are separate from the terminal economic value.

`OptionMarket` binds one `SpotQuote` and one `CarryFactors` horizon. It uses
F = S * DF_base / DF_quote and discounts Black-76 in quote currency. Pair,
as-of, and expiry mismatches are errors. Funding/financing assumptions must be
appropriate for the underlying: the model does not discover a market forward.
Alternatively, `OptionMarket::from_forward` accepts a supplied forward and quote
discount factor. Its implied base factor is a pricing input, not evidence of an
available lending yield. Spot bumps freeze those factors; use forward Greeks
when the independent risk factor is the quoted forward itself.

`implied_volatility` accepts a nonnegative premium for ONE long contract,
including its multiplier, in base or quote currency. The caller supplies an
explicit upper volatility bracket. An intrinsic-bound price returns zero as the
minimum compatible IV; an asymptotic upper-bound price has no finite IV.
There is no silent bracket expansion. Normalized lower-bound tolerance is
32 * machine epsilon * max(1, the normalized upper price bound).

`VolSmile` validates ordered strike/volatility nodes through discounted call
prices. Call-spread slopes must lie in [-DF_quote, 0] and increase with strike,
within a numerical tolerance of 1e-10 * DF_quote. Interpolation is linear in
call PRICE, followed by IV inversion. Consequently interpolated IV need not
be linear, nor flat between equal-volatility nodes. Pricing outside the supplied
strike range is rejected. The IV bracket can also limit an interior inversion.

This is one expiry. Calendar arbitrage, term structure, wing extrapolation,
calibration to bid/ask data, and dynamic skew models are subsequent work.

`value_option_portfolio` accepts one market snapshot/expiry and sums quote PV
and quote spot Greeks, even when individual contracts settle in base currency.
Cross-expiry/cross-pair books require additional markets and explicit aggregation.

Run:

```bash
bash scripts/check_crypto.sh
```

The new examples use pinned synthetic BTC/USD and ETH/USDC inputs. They have
no venue transport or execution authority. Dirac should persist input and
dataset identity, model/source revision, specification versions, and reports.
riskrt consumes sensitivities for policy; Pauli owns actual exercise/settlement
evidence and recovery. No wire contract is changed by this library extension.

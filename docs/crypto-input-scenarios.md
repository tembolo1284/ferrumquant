# Joint market-input portfolio scenarios

`run_input_scenarios` combines the observed-price and quote-anchor work from
Batches 08 and 09. One scenario changes spot, each dated forward bid/ask,
each quote-currency zero-rate node and a common absolute IV shift together.
It refits the full snapshot once and uses that fit for every option leg.
Every scenario starts from the original snapshot, independently of the others.

This completes a finite research milestone: calibrated inputs, individual
input buckets, and joint full revaluation of same-pair European option books.
It does not complete the broader crypto product roadmap.

## Inputs and retained evidence

- Use `OptionPosition` for an explicit option, annualized IV and signed contract
  count. Its new read-only accessors preserve the existing construction API.
- `InputScenario::new` requires a positive spot multiplier, exactly one positive
  multiplier per `ForwardCalibration.lines` entry, exactly one finite rate shift
  per original quote-anchor node, and one finite common absolute IV shift.
  Vectors follow original input order. Lengths are checked at application.
- Multipliers scale both bid and ask. Rate shifts are annual fractional zero
  rates in the original Simple or Continuous convention. `0.0001` is 1 bp;
  an IV shift of `0.01` is one volatility point. Negative resulting zero rates
  are allowed when the original curve convention remains valid. Shifted IVs
  must be nonnegative for every leg, including zero-quantity legs.
- Names are unique within a report. The public calibration is rebuilt and
  compared before pricing, even for empty books or no scenarios. The original
  quote window, identities, versions and source/receive timestamps are kept.

`InputScenarioReport` retains the verified original calibration, positions and
base valuation. Each result contains its scenario, synthetic calibration, full
leg valuations, quote P&L, and native settlement PV changes. Synthetic prices
with original timestamps remain hypothetical scenarios, not new observations.
The calibration identifier is unchanged; identify a result by its scenario too.

## Interpretation and currencies

All legs must have the same pair as the calibration; multiple expiries and
both quote/base settlement are supported. Quote PV sums all legs in that
pair's quote currency. Native PVs are grouped by asset code in sorted order.
They are an alternative representation of the same book; adding quote PV to
the native totals would double count value. USD, USDC, USDT and EUR remain
distinct. No cross-pair FX route or stablecoin equivalence is inferred.

P&L is the same-time model PV difference, excluding premiums, realized
cashflows, fees and elapsed-time financing. Native P&L subtracts like-currency
PV amounts. Multiplying that difference by the shocked spot does not in general
recover quote P&L: the initial native PV also changes its quote translation.
For one base-settled leg, with native PVs N0/N1 and spots S0/S1:

```text
quote P&L = N1*S1 - N0*S0
          = (N1-N0)*S1 + N0*(S1-S0)
```

A spot-only shock leaves dated forward quotes fixed and refits implied base
factors. It can therefore leave quote PV unchanged while changing base-native
PV. Moving spot and every forward together represents a different scenario.
Anchor discount factors are sampled at forward dates and then interpolated by
`MarketStrip` to option expiry, as in the existing calibration. No extrapolation
or replacement with a direct anchor query at option expiry is introduced.

Joint scenarios include nonlinear interactions through full revaluation; their
P&L need not equal the sum of separate shocks. IVs are explicit per position
and receive a common additive shift; there is no smile recalibration or smile
dynamics assumption. Greeks inside each leg retain their existing frozen-carry
meaning and are not gradients of the full market-input scenario operation.

## Validation and handoff

The whole report succeeds or returns an error. Invalid curves, out-of-range
expiries, pair mismatches, nonfinite results, sum overflow and requested moves
that round away fail without clipping or partial reports. Empty books have
zero quote PV and empty native/leg vectors; their market shocks are still
validated, while there are no option IV levels to shift.

`bash scripts/check_crypto.sh` includes `crypto_input_scenarios` and the crypto
tests. Reference checks cover deterministic discounted payoffs in both rate
conventions, log interpolation, put-call parity, native retranslation and
agreement with the independent bucket APIs.

After Batch 10 validates and is published, this is a natural session handoff.
Use its publication receipt for the exact main commit/tree and its validation
receipt for test counts and file hashes. Batch 10 starts from published Batch 09
`c9c56b2109c42c4cb9f80e7127d0de2067ffc999`. Carry forward this document and
`docs/crypto-roadmap.md`, plus the latest source, into the next session.
Suggested next milestone: option quote ingestion, IV calibration evidence and
explicit smile/wing policies, before additional product families. Settlement
lifecycle, swaps/exotics and crypto/FX reporting remain separate roadmap work.
Limits and reservations stay in riskrt; execution evidence stays in Pauli;
strategy selection stays in Dirac. Scenario valuation grants no order approval.

# Sensitivity to observed spot and forward quotes

`forward_quote_risk` prices one European option against a `ForwardCalibration`
and reports one bucket per original input observation. Spot comes first, followed
by the dated quotes in maturity order. Instrument/specification/source IDs,
timestamps, pairs and forward-versus-futures-proxy labels remain visible.
The report retains the original calibration, option, IV, quantity and bump size.

For each bucket, bid and ask both scale by `1 +/- relative_bump`. Their
proportional spread is preserved. The quote discount anchor, other price
observations, option IV, expiry, as-of and signed contract quantity stay fixed.
The forward strip is rebuilt for each direction. Interpolated options therefore
respond to the quoted nodes that support their maturity, through the existing
log-forward interpolation. There is no extrapolation or implicit FX conversion.

The derivative coordinate is one absolute unit of the selected midpoint price,
in quote currency per base unit. Delta is PV per price unit; gamma is PV per
squared price unit. Quote derivatives use quote PV. Settlement derivatives use
native settlement PV. These floating-point derivatives are analytical exposures,
not rounded venue hedge quantities. Apply the contract multiplier only once.

Actual represented midpoint steps are retained as `down_mid` and `up_mid`.
For unequal left/right steps a and b, with values V-, V0 and V+:

```text
backward = (V0 - V-) / a
forward  = (V+ - V0) / b
delta    = b/(a+b) * backward + a/(a+b) * forward
gamma    = 2 * (forward - backward) / (a+b)
```

These are finite-bump estimates. Bump choice, truncation error and cancellation
matter. A positive finite relative bump below one is required. Rounded-away,
underflowing or overflowing steps fail. Both directions must price successfully;
there is no one-sided fallback. The complete result is returned or an error.

## Distinguish quote inputs from frozen carry

The existing `OptionValuation.quote_spot_greeks` holds implied carry fixed, so a
spot move also moves the forward. The new spot-input bucket holds observed
forwards fixed and recalibrates implied base factors. Under the current Black-76
model with fixed IV and quote discounting, quote PV then has zero spot-input
derivative, up to numerical error. This does not imply that an option has no
economic spot exposure; these are different assumptions about market moves.

For a base-settled option the current native PV is quote PV / spot. At fixed
forward quotes its spot-input delta is -quote_PV/spot^2 and its gamma is
2*quote_PV/spot^3. Dividing quote delta by spot would miss this exposure.
Interpolated forward-node gammas can also be negative because of the curvature
of log interpolation, even when the option's forward gamma is nonnegative.

## Validation and scope

The public calibration report is reconstructed from its retained observations,
window and anchor and compared before use. Editing only derived fields or the
model version is rejected. Historical timestamps stay historical; reconstruction
does not make them live or authenticate their sources.

This operation allocates and refits per bucket. It serves research and pricing
risk; it is not an execution-path admission check. It provides same-time model
sensitivities, excluding fills, transaction costs, funding cashflows, margin,
collateral, time roll and ledger postings. No hedge is submitted or approved.
The IV is supplied and held fixed; smile recalibration and quote-anchor rate
sensitivities require separate conventions and later work.

Run `bash scripts/check_crypto.sh` for all crypto checks and examples, including
`crypto_quote_risk`. Independent references cover zero-volatility linear payoffs,
log-interpolation chain rules, put-call parity and native quotient risk. Other
tests cover direct Black Greeks, evidence preservation, distinct currencies,
position signs, invalid inputs, edited reports and numerical failures.

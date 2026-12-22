# Option values and risk units

Multipliers are BASE units per contract for both option settlement styles.
This differs from the quote-unit multiplier of an inverse futures contract.
Signed contract counts are applied exactly once. Values are analytical f64
outputs; authoritative fee/quantity rounding stays at the exact boundary.

For quote-settled calls, expiry payoff is units * max(S_T - K, 0).
For base-settled calls, divide that quote payoff by the same S_T fixing.
Puts replace S_T - K with K - S_T. The base PV conversion V_B = V_Q / S
uses current spot, whereas the terminal payoff uses expiry spot. Using K
or current spot in the expiry denominator changes the payoff.

With deterministic financing factors held fixed, write a = F / S. Quote spot
delta is quote forward delta * a; quote spot gamma is forward gamma * a^2.
All price derivatives are per +1 absolute price unit, not per 1% price move.
Vega is per +1.0 absolute volatility; divide by 100 for one volatility point.

Base-valued spot sensitivities differentiate the complete quotient:

```text
delta_B = (delta_Q - V_Q / S) / S
gamma_B = (gamma_Q - 2 * delta_Q / S + 2 * V_Q / S^2) / S
vega_B  = vega_Q / S
```

These are derivatives of PV in the named currency. They are not an exchange's
margin delta or an automatically executable hedge amount. Collateral and the
whole portfolio affect hedging decisions. No native-currency Greeks are mixed
into quote-currency portfolio risk.

Delta/gamma/vega freeze volatility. Smile valuation freezes the resolved strike
volatility. Theta, rho, calibrated skew dynamics, and sticky-delta risk are not
implemented in this batch. At zero volatility/ATM the derivative is not unique;
the inherited core intrinsic branch returns zero delta at that kink.

OptionMarket handles strictly positive time to expiry. At expiry use `payoff`
for economic value and venue-specific evidence for exercise/accounting. Some
venues settle through an intermediate futures position; a cash-equivalent
payoff alone does not describe the resulting accounting event sequence.

Venue convention references (not claims of account/product eligibility):

- https://support.deribit.com/hc/en-us/articles/31424939096093-Inverse-Options
- https://support.deribit.com/hc/en-us/articles/31424932728093-Linear-USDC-Options

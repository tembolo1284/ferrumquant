# Recalibrated option premium risk

Run cargo run -p fq-crypto --example crypto_premium_risk --locked.

Pass a SurfaceFit, a nonempty book and distinct PremiumBump requests to
risk_option_premiums. Each ID and specification version selects one original
quote. Both sides move together by plus or minus h in quote currency per
base unit. Multiply h by the contract multiplier for per-contract feeds.
Divide by current spot for base premiums. The synthetic quote retains its
source and timestamps. Each normalized side and midpoint must move within
1e-8 of the requested shift in relative terms.

Every direction starts at the original snapshot. Rebuild the affected
chain, refit all smiles under the original policies, check the common K/F
grid and reprice the whole book. A failed shift, fit or valuation rejects
the report. A directional failure carries the ID, direction and cause.
Inspect scaled RMS and spread misses by expiry even on successful fits.

For signed quote PV changes U and D, slope is (U-D)/(2h) and curvature
is (U+D)/h^2. These are finite differences. Binding weight constraints
can create kinks and small bumps amplify numerical noise. Check several
bump sizes before interpreting curvature. Analytical Greeks freeze IV.

The synthetic book shorts four half-year ATM calls settled in BTC and
buys four one-year ATM calls settled in USD, each on 0.25 BTC. Shift the
half-year premium by 0.05 USD/BTC. Independent weights leave the far
leg unchanged. Shared weights give far slope +0.10579959 BTC and net
slope -0.02371854 BTC. Reference slopes use the projection of a unit
quote move onto the two Black price differences by QR with equal spreads.

Quote and settlement changes describe the same legs. Keep native amounts
separate by asset. For BTC PV N and spot S, the USD change equals
S1*(N1-N0) + N0*(S1-S0). Retranslation is zero here because spot stays
fixed. Do not add native PV to quote PV. USD, USDC, USDT and EUR remain
distinct. No time roll, fills or fees enter these synthetic scenarios.
Market validation remains open.

# Held-out option relative value

Supply strike_relative_value with chains built without either right at
the target strike and expiry. Derive forwards, grids and menus without
the omitted quote. Callers own this independence. The scorer also rejects
training IDs, repeated strikes, extrapolation, invalid mid IVs and calendar
crossings at target K/F. Use the fitted expiry smile directly, including
between grid knots. Retain the linear interpolation control for comparison.

Each weight mode selects its own basis on the same training data. Shift
both sides of one retained premium by plus and minus h in quote per base.
For each direction refit weights and also rerun the original ordered menu.
Keep the target quote, spot, forwards and time unchanged. Failed comparisons
return the mode and cause, plus the direction for failed stresses.

The initial range spans both selected predictions. The stressed range adds
eight predictions. Rich means the bid exceeds every price. Cheap means
the ask is below every price. Inside includes both boundaries and requires
every price inside. All other outcomes are Mixed. The signed edge is the
closest model price minus ask for Cheap or minus bid for Rich, zero otherwise.
Premium and IV residuals are model minus midpoint. IV is decimal. Divide
premium error by the larger of half spread and the training spread floor.
Compare prices in quote per base. Native and quote PV are per contract.

Run cargo run --release --locked -p fq-crypto --example crypto_relative_value
with -- PANEL for the normalized Batch 21 sample. Bump the nearest other
strike of that expiry by 0.000025 UNIT per base. Break ties toward the
lower strike. Endpoints are edge records. Reject records preserve errors.

The rv fields are cutoff, target, neighbour, step, training forward, K/F,
bid, ask, mid IV, initial and stressed classes, both signed edges and
absolute model gaps in premium and IV. PerExpiry then Shared each give
base/down/up winner indices, fitted premium, fitted IV, premium error,
scaled error, IV error, signed edge, fixed down/up and reselected down/up.

These are conditional model comparisons over overlapping cuts with unit
spot, forward and discount. A common edge omits fees, liquidity, hedging
and future moves. Dirac owns research decisions. No orders are emitted.

# Risk under discrete basis selection

BasisRisk selects the unshocked winner once. Every comparison uses that
base PV, identical signed legs and the same raw moves at one timestamp.

* Frozen IV reprices each original leg volatility on shocked markets.
* Fixed refits the weights with the winning bases using Batch 17.
* Reselected repeats the original ordered Cartesian search on shocked
  chains. Slot zero retains the seed bases. The first minimum wins.
  Compare actual basis parameters by expiry when identifying switches.

Retain trial losses and failures, the grid, spread floors, wing policies
and weight mode. A failed fixed refit prevents a matched comparison.
The fixed scenario alone contains standalone attribution. For each
base-settled leg, quote P&L equals shocked spot times native P&L plus
base native PV times the spot change. Sum quote P&L across legs only.

Premium bumps move both sides by h in quote per base, converted to feed
units. Frozen IV gives zero for premium-only moves. With down and up
quote PV changes d and u, left and right slopes are -d/h and u/h.
Their mean is the central slope. Curvature is (u+d)/h^2. Reject incomplete
pairs. A basis switch can dominate these finite differences. Check both
one-sided slopes and changes after halving h before interpreting risk.

Run cargo run --release --locked -p fq-crypto --example crypto_basis_risk
with -- PANEL to use Batch 21 panel.txt. Use all ten quotes per group.
At each cutoff short one January and buy one March base-settled ATM call,
each on one base unit at K/F = 1. Bump the nearest observed strike in
each expiry separately, taking the first in chain order on ties.
Steps are 0.0001, 0.00005 and 0.000025 UNIT per base, with normalized
spot, forward and discount equal to one. A risk line records cutoff,
asset, mode, target, step, base/down/up winner indices, frozen slope,
then left, right, central and curvature for fixed and reselected.
A reject line gives the failed pair and reason. Invalid base groups stop
the replay. The cuts overlap. This is conditional sensitivity on a short
historical panel. No held-out score, realized USD P&L or hedge is implied.

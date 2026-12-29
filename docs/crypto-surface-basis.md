# Finite choice of mixture bases

Start from an existing checked SurfaceFit. Pass select_surface_basis one
ordered slice of additional SmileBasis choices per expiry. An empty slice
keeps that expiry's basis. Every row retains its original half-spread
floor. Malformed choices, floor changes, missing menus and products over
4096 combinations fail before any search. Include the baseline in the
product by adding one to every menu length.

Trial zero keeps all original bases. Increment the first expiry fastest.
For every subsequent combination refit all weights under the original
mode, chain evidence, IV cap, common grid and wing permissions. Shared
uses one common weight vector even when bases differ. Retain the error
for any failed fit, including calendar crossings. Minimize the sum of
squared scaled premium residuals over all original observations. The
earliest exact tie wins. This preserves the baseline loss or improves it.
Individual rows, spread hits and risks may worsen. The optimum is limited
to this finite menu and the checked grid.

The selected fit is a regular SurfaceFit. Premium and joint shocks hold
its selected bases fixed and recalibrate weights. A fresh discrete search
under each shock is a different risk definition. Greeks still freeze IV.
No change to default calibration, pricing, currency or settlement rules.

## Batch 18 comparison

Run cargo run -p fq-crypto --locked --example crypto_surface_basis for the
synthetic case. Append -- /path/to/snapshot.txt for the archived replay.
Use the exact external snapshot described in crypto-inverse-replay.md.
SHA256 4652f5713c60c44cc53a99e41d44623c05e68196bd1691fb45613cfba5a40f9f

Compare fixed and selected bases on the same normalized quotes. The 36
extra bases combine core vols 0.25, 0.40, 0.50, 0.60 with wide vols 0.70,
0.95, 1.30 and shifts 0.025, 0.075, 0.15. With the incumbent on each
expiry that gives 1369 trials per asset, cutoff and mode. Keep the 0.0001
floor. Measure hits on original bid/ask intervals and RMS on weighted
midpoint errors from the smooth smiles. Grid interpolation can differ.

Reuse applies the first cutoff's winning bases to the second cutoff with
weights refitted to the second quotes. Report rejections and probe failures.
Compare normalized premium slopes only for matching instrument IDs. These
two snapshots are five seconds apart and may share quotes. Reuse measures
short-term sensitivity to basis choice. It cannot establish independent
forecast accuracy, tradability or USD portfolio hedge performance.

# Inverse option research export v1

From the repository root run
`python3 -B scripts/option_research.py PANEL RELATIVE NEW_DIRECTORY`.
Use the Deribit panel in crypto-inverse-panel.md and its matching
crypto_relative_value output in crypto-relative-value.md. Keep both
inputs and the export outside Git. The program prints the SHA256 of
manifest.json. Pin this digest in a separately verified validation receipt.

## Read the bundle

From Python with scripts on the module path, call
`option_research.read_verified(Path(folder), expected_digest)`.
Supply the digest from the trusted receipt. The reader checks both files
before returning any rows. Hashes bind exact bytes to the receipt. They
cannot authenticate an arbitrary data supplier or prove the fits ran.
Retain the producer revision, input hashes and receipt with research results.

The manifest identifies fq.inverse.relative.v1, the producer, status counts
and SHA256 of each input and records.jsonl. JSON uses sorted keys, compact
separators, UTF-8 and one LF per record. Records sort by (cutoff_us, symbol).
A repeated observation at a later cutoff keeps its original source_us and
received_us. All times use the Unix epoch in the indicated units.

## Field conventions

- BTC or ETH inverse European option, strike and observed forward in USD,
  settlement in base coin. Replay assumes one base unit per contract.
  Source bid, mark and ask in coin_per_base and venue_iv_pct plus forward_usd
  retain panel decimal strings. A mark outside the spread gets a flag.
- Endpoints are excluded. Rejected interior targets retain the producer's
  reason. Only valued records contain valuation. Missing, duplicate or
  inconsistent records invalidate the export.
- The target strike is omitted before computing the expiry upper median
  training_forward_usd. Use K/F with unit spot, forward and discount.
  Prices, shocks and edges use synthetic UNIT per base. No USD, USDC,
  USDT or EUR PV is inferred. Fitted IV and midpoint IV use decimal units.
- PerExpiry and Shared each retain the fair premium, IV, model minus
  midpoint errors, spread-scaled premium error, signed edge and basis
  winners. Scale is max(half spread, 0.0001). Down and up move both
  sides of the neighbour by minus or plus 0.000025. Fixed refits weights.
  Reselected repeats the basis search. Gaps are absolute model differences.
- Initial spans two prices. Fixed includes the four weight refits.
  Stressed also includes the four reselections. Rich lies wholly below
  bid, Cheap wholly above ask and Inside within the closed spread.
  Mixed covers the remaining cases. Only Rich and Cheap have nonzero
  signed edge, measured from the nearest spread boundary.

Dirac can study these overlapping observations. They do not measure
future returns or executable liquidity. This export grants no admission
or execution authority. Market validation remains open.

# Inverse IV comparison and normalized replay

Run cargo run -p fq-crypto --locked --example crypto_inverse_replay.
Offline reference rows are separate observations, never one chain.
BTC data uses the two 9 June put observations in the options_chain preview
at https://docs.tardis.dev/downloadable-csv-files/data-types .
ETH uses the example response for the December call at
https://eulerpool.com/financial-data-api/derivatives-crypto-options-chains .
Receipt time is unavailable for ETH. Only event-time comparison applies.

For the convention at https://support.deribit.com/hc/en-us/articles/31424939096093-Inverse-Options
the implied rate is ln(F/S)/T. Divide a discounted Black premium by S
to get Black(1,K/F) in coin per base. No observed index is required.
Use ACT/365F at source time, solve to 500% IV and reprice to 1e-10.
Prices must be strictly inside the IV bounds. Report mark outside spread.
Published IV percent is an independent comparison. One volatility basis
point is 0.0001. The 2 bp test bound applies only to the nine sample points.

For a local Deribit 2024-01-01 Tardis OPTIONS.csv.gz file run
python3 scripts/select_inverse_sample.py OPTIONS.csv.gz snapshot.txt
then cargo run -p fq-crypto --locked --example crypto_inverse_replay -- snapshot.txt
if complete groups were found. Output must be a new file. The selector uses
at most 4 MiB compressed and 24 MB decoded. Complete lines only. The prefix
does not establish whole-day coverage or checksum the entire archive.
Require a later arrival beyond each cutoff and a matching dated index.

Version 1 columns are cutoff microseconds, inverse symbol, source and
receipt microseconds, expiry milliseconds, strike, forward, bid/mark/ask
coin per base, and bid/mark/ask IV percent. A dash means missing receipt.
Use last arrival by 5 and 10 seconds UTC. Count stale, missing and crossed
quotes. No fallback to prior ticks. Take the nearest eligible OTM-side
strike within 0.035 of each of five K/F targets per expiry, January 26
and March 29. Require ten ticks per asset and cut. No IV-error filtering.

For research, use each expiry's upper median forward and reject dispersion
above 10 bp. Check clocks at microsecond precision before flooring to ms.
Normalize strikes by this forward, use one UNIT for spot and forward with
unit discount. UNIT is an artificial coordinate, never USD or a stablecoin.
Use both weight policies on 0.95, 1 and 1.05 K/F with wings disabled.
Report side issues, scaled RMS, spread hits and minimum calendar gap.
Probe the near ATM unit call with a symmetric 1e-6 premium bump to the
nearest selected strike. Compare slopes only for matching IDs and mode.
A replay can report failures. Successful replay alone establishes neither
market-wide validity nor tradability. Original USD PV, independent index
verification and actual venue metadata versions remain outside this check.

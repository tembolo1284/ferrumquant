//! Explicit price observations for reproducible analytical snapshots.
//! Timestamp checks establish consistency with a supplied clock and policy;
//! they do not establish feed authenticity, executable size or live authority.

use crate::{AssetPair, CryptoError, positive};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BidAsk {
    bid: f64,
    ask: f64,
}

impl BidAsk {
    pub fn new(bid: f64, ask: f64) -> Result<Self, CryptoError> {
        positive("bid price", bid)?;
        positive("ask price", ask)?;
        if bid > ask {
            return Err(CryptoError::Invalid("bid exceeds ask"));
        }
        Ok(Self { bid, ask })
    }
    pub fn bid(self) -> f64 {
        self.bid
    }
    pub fn ask(self) -> f64 {
        self.ask
    }
    pub fn mid(self) -> f64 {
        self.bid + 0.5 * (self.ask - self.bid)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservationTimes {
    pub source_unix_ms: u64,
    pub received_unix_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteInstrument {
    Spot,
    Forward {
        expiry_unix_ms: u64,
    },
    /// Explicit deterministic proxy; margin/convexity adjustments are absent.
    DatedFutureProxy {
        expiry_unix_ms: u64,
    },
}

impl QuoteInstrument {
    pub fn expiry_unix_ms(self) -> Option<u64> {
        match self {
            Self::Spot => None,
            Self::Forward { expiry_unix_ms } | Self::DatedFutureProxy { expiry_unix_ms } => Some(expiry_unix_ms),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PriceObservation {
    instrument_id: String,
    specification_version: u64,
    pair: AssetPair,
    instrument: QuoteInstrument,
    prices: BidAsk,
    source_id: String,
    times: ObservationTimes,
}

impl PriceObservation {
    pub fn new(
        instrument_id: impl Into<String>,
        specification_version: u64,
        pair: AssetPair,
        instrument: QuoteInstrument,
        prices: BidAsk,
        source_id: impl Into<String>,
        times: ObservationTimes,
    ) -> Result<Self, CryptoError> {
        let instrument_id = instrument_id.into();
        let source_id = source_id.into();
        for id in [&instrument_id, &source_id] {
            if id.is_empty() || id.len() > 256 || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(CryptoError::Invalid("observation identity must be 1..=256 bytes without whitespace/control characters"));
            }
        }
        if specification_version == 0 || instrument.expiry_unix_ms() == Some(0) {
            return Err(CryptoError::Invalid("observation version and dated expiry must be positive"));
        }
        Ok(Self { instrument_id, specification_version, pair, instrument, prices, source_id, times })
    }
    pub fn instrument_id(&self) -> &str {
        &self.instrument_id
    }
    pub fn specification_version(&self) -> u64 {
        self.specification_version
    }
    pub fn pair(&self) -> &AssetPair {
        &self.pair
    }
    pub fn instrument(&self) -> QuoteInstrument {
        self.instrument
    }
    pub fn prices(&self) -> BidAsk {
        self.prices
    }
    pub fn source_id(&self) -> &str {
        &self.source_id
    }
    pub fn times(&self) -> ObservationTimes {
        self.times
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuoteWindow {
    as_of_unix_ms: u64,
    max_source_age_ms: u64,
    max_receive_age_ms: u64,
}

impl QuoteWindow {
    /// Zero age limits require timestamps equal to as-of. Clocks must already
    /// be normalized by the caller; future timestamps are not clamped.
    pub fn new(as_of_unix_ms: u64, max_source_age_ms: u64, max_receive_age_ms: u64) -> Self {
        Self { as_of_unix_ms, max_source_age_ms, max_receive_age_ms }
    }
    pub fn as_of_unix_ms(self) -> u64 {
        self.as_of_unix_ms
    }
    pub fn validate(self, observation: &PriceObservation) -> Result<(), CryptoError> {
        self.validate_times(observation.times, observation.instrument.expiry_unix_ms())
    }

    pub(crate) fn validate_times(self, times: ObservationTimes, expiry: Option<u64>) -> Result<(), CryptoError> {
        if times.source_unix_ms > times.received_unix_ms || times.received_unix_ms > self.as_of_unix_ms {
            return Err(CryptoError::Invalid("observation timestamps require source <= received <= snapshot"));
        }
        if self.as_of_unix_ms - times.source_unix_ms > self.max_source_age_ms {
            return Err(CryptoError::Invalid("observation source timestamp is stale"));
        }
        if self.as_of_unix_ms - times.received_unix_ms > self.max_receive_age_ms {
            return Err(CryptoError::Invalid("observation receive timestamp is stale"));
        }
        if expiry.is_some_and(|expiry| expiry <= self.as_of_unix_ms) {
            return Err(CryptoError::Invalid("observation expiry is not after snapshot"));
        }
        Ok(())
    }
}

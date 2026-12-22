//! One spot/as-of snapshot with expiry-specific forwards and discount factors.
//! Between quotes, forward and quote DF interpolate logarithmically. No
//! maturity extrapolation or inferred venue funding rule is supplied.

use crate::{OptionError, OptionMarket, SpotQuote, checked, finite, positive};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForwardQuote {
    pub expiry_unix_ms: u64,
    pub forward: f64,
    pub quote_discount: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarketStrip {
    spot: SpotQuote,
    quotes: Vec<ForwardQuote>,
}

impl MarketStrip {
    pub fn new(spot: SpotQuote, quotes: Vec<ForwardQuote>) -> Result<Self, OptionError> {
        if quotes.is_empty() {
            return Err(OptionError::Invalid("market strip needs at least one quote"));
        }
        let mut previous = spot.as_of_unix_ms();
        for quote in &quotes {
            if quote.expiry_unix_ms <= previous {
                return Err(OptionError::Invalid("forward expiries must increase after valuation"));
            }
            OptionMarket::from_forward(spot.clone(), quote.expiry_unix_ms, quote.forward, quote.quote_discount)?;
            previous = quote.expiry_unix_ms;
        }
        Ok(Self { spot, quotes })
    }

    pub fn spot(&self) -> &SpotQuote {
        &self.spot
    }

    pub fn quotes(&self) -> &[ForwardQuote] {
        &self.quotes
    }

    pub fn market(&self, expiry_unix_ms: u64) -> Result<OptionMarket, OptionError> {
        let quote = match self.quotes.binary_search_by_key(&expiry_unix_ms, |quote| quote.expiry_unix_ms) {
            Ok(i) => self.quotes[i],
            Err(i) if i > 0 && i < self.quotes.len() => {
                let (left, right) = (self.quotes[i - 1], self.quotes[i]);
                let weight = (expiry_unix_ms - left.expiry_unix_ms) as f64 / (right.expiry_unix_ms - left.expiry_unix_ms) as f64;
                let blend = |a: f64, b: f64| (a.ln() + weight * (b.ln() - a.ln())).exp();
                ForwardQuote { expiry_unix_ms, forward: blend(left.forward, right.forward), quote_discount: blend(left.quote_discount, right.quote_discount) }
            }
            _ => return Err(OptionError::Invalid("expiry is outside the market strip")),
        };
        OptionMarket::from_forward(self.spot.clone(), expiry_unix_ms, quote.forward, quote.quote_discount)
    }

    /// Same-time analytical shock: fixed base factors; F scales with spot
    /// and exp(quote_rate_shift*T), quote DF with exp(-quote_rate_shift*T).
    /// A quote-rate shift is NOT an exchange perpetual funding-rate shock.
    pub fn shocked(&self, spot_multiplier: f64, quote_rate_shift: f64) -> Result<Self, OptionError> {
        positive("spot multiplier", spot_multiplier)?;
        finite("quote rate shift", quote_rate_shift)?;
        let spot = SpotQuote::new(self.spot.pair().clone(), checked("shocked spot", self.spot.price() * spot_multiplier)?, self.spot.as_of_unix_ms())?;
        let mut quotes = Vec::with_capacity(self.quotes.len());
        for quote in &self.quotes {
            let time = (quote.expiry_unix_ms - self.spot.as_of_unix_ms()) as f64 / (365.0 * 86_400_000.0);
            let shift = checked("quote rate shock exponent", quote_rate_shift * time)?;
            quotes.push(ForwardQuote {
                expiry_unix_ms: quote.expiry_unix_ms,
                forward: checked("shocked forward", quote.forward * spot_multiplier * shift.exp())?,
                quote_discount: checked("shocked quote discount", quote.quote_discount * (-shift).exp())?,
            });
        }
        Self::new(spot, quotes)
    }
}

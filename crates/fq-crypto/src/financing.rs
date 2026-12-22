//! Currency-specific ACT/365F financing inputs, with explicit rate conventions.
//! Curves interpolate log discount factors and never extrapolate. Borrowing,
//! lending, credit, capacity and lockup eligibility are caller selections.

use crate::{Asset, CarryFactors, CryptoError, Money, SpotQuote, checked, finite, positive};

const YEAR_MS: f64 = 365.0 * 86_400_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateConvention {
    /// Annual fractional zero rate: accumulation is `1 + r * T`.
    Simple,
    /// Annual fractional zero rate: accumulation is `exp(r * T)`.
    Continuous,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateNode {
    pub maturity_unix_ms: u64,
    pub annual_rate: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinancingCurve {
    curve_id: String,
    currency: Asset,
    as_of_unix_ms: u64,
    convention: RateConvention,
    nodes: Vec<RateNode>,
    log_discounts: Vec<f64>,
}

impl FinancingCurve {
    /// Nodes are zero rates from this as-of, NOT successive interval rates.
    /// The implicit as-of discount factor is one. Negative rates are allowed
    /// when both discount and accumulation factors remain positive and finite.
    pub fn new(
        curve_id: impl Into<String>,
        currency: Asset,
        as_of_unix_ms: u64,
        convention: RateConvention,
        nodes: Vec<RateNode>,
    ) -> Result<Self, CryptoError> {
        let curve_id = curve_id.into();
        if curve_id.is_empty() || curve_id.len() > 256 || curve_id.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(CryptoError::Invalid("curve identity must be 1..=256 bytes without whitespace/control characters"));
        }
        if nodes.is_empty() {
            return Err(CryptoError::Invalid("financing curve needs at least one node"));
        }
        let mut previous = as_of_unix_ms;
        let mut log_discounts = Vec::with_capacity(nodes.len());
        for node in &nodes {
            if node.maturity_unix_ms <= previous {
                return Err(CryptoError::Invalid("financing maturities must increase strictly after as-of"));
            }
            finite("annual financing rate", node.annual_rate)?;
            let years = (node.maturity_unix_ms - as_of_unix_ms) as f64 / YEAR_MS;
            let rt = checked("financing rate times maturity", node.annual_rate * years)?;
            let log_discount = match convention {
                RateConvention::Continuous => -rt,
                RateConvention::Simple => {
                    if rt <= -1.0 {
                        return Err(CryptoError::Invalid("simple accumulation must be positive"));
                    }
                    -rt.ln_1p()
                }
            };
            positive("financing discount factor", log_discount.exp())?;
            positive("financing accumulation factor", (-log_discount).exp())?;
            log_discounts.push(log_discount);
            previous = node.maturity_unix_ms;
        }
        Ok(Self { curve_id, currency, as_of_unix_ms, convention, nodes, log_discounts })
    }

    pub fn curve_id(&self) -> &str {
        &self.curve_id
    }

    pub fn currency(&self) -> &Asset {
        &self.currency
    }

    pub fn as_of_unix_ms(&self) -> u64 {
        self.as_of_unix_ms
    }

    pub fn convention(&self) -> RateConvention {
        self.convention
    }

    pub fn nodes(&self) -> &[RateNode] {
        &self.nodes
    }

    /// Discount from `start` to `end`, both inside the supplied coverage.
    pub fn discount(&self, start: u64, end: u64) -> Result<f64, CryptoError> {
        positive("interval discount factor", self.log_interval(start, end)?.exp())
    }

    pub fn accumulation(&self, start: u64, end: u64) -> Result<f64, CryptoError> {
        positive("interval accumulation factor", (-self.log_interval(start, end)?).exp())
    }

    /// Interest on a nonnegative principal; positive means cost for a borrower
    /// or income for a lender. Principal is excluded. No reinvestment of other
    /// cashflows, variable utilization, fees or account rounding is inferred.
    pub fn interest(&self, principal: &Money, start: u64, end: u64) -> Result<Money, CryptoError> {
        if principal.currency() != &self.currency || principal.amount() < 0.0 {
            return Err(CryptoError::Invalid("financing principal needs matching currency and nonnegative amount"));
        }
        let log_growth = -self.log_interval(start, end)?;
        positive("interval accumulation factor", log_growth.exp())?;
        let growth = checked("financing interest factor", log_growth.exp_m1())?;
        Money::new(checked("financing interest", principal.amount() * growth)?, self.currency.clone())
    }

    fn log_interval(&self, start: u64, end: u64) -> Result<f64, CryptoError> {
        if end < start {
            return Err(CryptoError::Invalid("financing interval is reversed"));
        }
        checked("log interval discount", self.log_discount(end)? - self.log_discount(start)?)
    }

    fn log_discount(&self, timestamp: u64) -> Result<f64, CryptoError> {
        if timestamp < self.as_of_unix_ms {
            return Err(CryptoError::Invalid("financing query precedes curve as-of"));
        }
        if timestamp == self.as_of_unix_ms {
            return Ok(0.0);
        }
        match self.nodes.binary_search_by_key(&timestamp, |n| n.maturity_unix_ms) {
            Ok(i) => Ok(self.log_discounts[i]),
            Err(i) if i < self.nodes.len() => {
                let (left_time, left_log) = if i == 0 { (self.as_of_unix_ms, 0.0) } else { (self.nodes[i - 1].maturity_unix_ms, self.log_discounts[i - 1]) };
                let fraction = (timestamp - left_time) as f64 / (self.nodes[i].maturity_unix_ms - left_time) as f64;
                checked("interpolated log discount", left_log * (1.0 - fraction) + self.log_discounts[i] * fraction)
            }
            Err(_) => Err(CryptoError::Invalid("financing query exceeds last maturity")),
        }
    }
}

/// Spot-forward financing benchmark using separately selected base lending
/// and quote borrowing curves. Neither an option-implied yield nor a funding
/// forecast establishes that these financing terms can actually be obtained.
pub fn financed_carry(
    spot: &SpotQuote,
    expiry_unix_ms: u64,
    base_lending: &FinancingCurve,
    quote_borrowing: &FinancingCurve,
) -> Result<CarryFactors, CryptoError> {
    if base_lending.currency() != spot.pair().base() || quote_borrowing.currency() != spot.pair().quote() {
        return Err(CryptoError::Invalid("carry curves must match base lending and quote borrowing currencies"));
    }
    let now = spot.as_of_unix_ms();
    for curve in [base_lending, quote_borrowing] {
        if curve.as_of_unix_ms() != now {
            return Err(CryptoError::TimestampMismatch { expected: now, actual: curve.as_of_unix_ms() });
        }
    }
    CarryFactors::new(spot.pair().clone(), now, expiry_unix_ms, base_lending.discount(now, expiry_unix_ms)?, quote_borrowing.discount(now, expiry_unix_ms)?)
}

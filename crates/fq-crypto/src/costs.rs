//! Quote-currency execution-cost estimates. One basis point is 0.0001.
//! Inputs are nonnegative cost magnitudes, applied to absolute notional.
//! Use a mid/reference price with explicit half-spread and slippage estimates;
//! when inputs already include those effects, supply zero for those fields.
//! Actual venue fees, rebates, fee currencies, and rounding are reconciled
//! separately. These estimates are not authoritative fee postings.

use crate::{CryptoError, Money, checked, finite};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ExecutionCosts {
    fee_bps: f64,
    half_spread_bps: f64,
    slippage_bps: f64,
}

impl ExecutionCosts {
    pub fn new(fee_bps: f64, half_spread_bps: f64, slippage_bps: f64) -> Result<Self, CryptoError> {
        for (field, value) in [("fee bps", fee_bps), ("half-spread bps", half_spread_bps), ("slippage bps", slippage_bps)] {
            finite(field, value)?;
            if value < 0.0 {
                return Err(CryptoError::Number { field, value });
            }
        }
        checked("total execution bps", fee_bps + half_spread_bps + slippage_bps)?;
        Ok(Self { fee_bps, half_spread_bps, slippage_bps })
    }

    pub fn fee_bps(self) -> f64 {
        self.fee_bps
    }

    pub fn half_spread_bps(self) -> f64 {
        self.half_spread_bps
    }

    pub fn slippage_bps(self) -> f64 {
        self.slippage_bps
    }

    pub fn total_bps(self) -> f64 {
        self.fee_bps + self.half_spread_bps + self.slippage_bps
    }

    /// Cost has the notional's currency and is nonnegative for either side.
    pub fn charge(self, signed_notional: &Money) -> Result<Money, CryptoError> {
        let value = checked("execution cost", signed_notional.amount().abs() * (self.total_bps() / 10_000.0))?;
        Money::new(value, signed_notional.currency().clone())
    }
}

/// Separate assumptions for the four executions in a round trip.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StrategyCosts {
    pub spot_entry: ExecutionCosts,
    pub spot_exit: ExecutionCosts,
    pub hedge_entry: ExecutionCosts,
    pub hedge_exit: ExecutionCosts,
}

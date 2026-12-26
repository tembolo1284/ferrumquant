//! Frozen-IV option risk under explicit local flat-carry conventions.
//! Effective zero rates reproduce the input discount factors at this expiry.
//! They do not establish executable borrowing/lending terms or curve dynamics.

use crate::{AssetPair, EuropeanOption, OptionError, OptionMarket, OptionSettlement, OptionValuation, checked, positive};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CarryGreeks {
    /// dPV/d(elapsed ACT/365F year), holding spot, IV and effective rates fixed.
    pub theta_per_year: f64,
    /// dPV/d(base annual continuously-compounded zero rate), per +1.0.
    pub base_rho: f64,
    /// dPV/d(quote annual continuously-compounded zero rate), per +1.0.
    pub quote_rho: f64,
}

impl CarryGreeks {
    pub fn theta_per_day(self) -> f64 {
        self.theta_per_year / 365.0
    }

    /// First-order PV change for +1 bp in the base rate, with IV fixed.
    pub fn base_rho_per_bp(self) -> f64 {
        self.base_rho * 0.0001
    }

    /// First-order PV change for +1 bp in the quote rate, with IV fixed.
    pub fn quote_rho_per_bp(self) -> f64 {
        self.quote_rho * 0.0001
    }

    pub(crate) fn checked(theta_per_year: f64, base_rho: f64, quote_rho: f64) -> Result<Self, OptionError> {
        Ok(Self {
            theta_per_year: checked("option theta", theta_per_year)?,
            base_rho: checked("option base rho", base_rho)?,
            quote_rho: checked("option quote rho", quote_rho)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionRisk {
    /// Version of the differential-risk conventions in this report.
    pub model_version: u32,
    pub pair: AssetPair,
    /// Existing PV and delta/gamma/vega report, including identity and units.
    pub valuation: OptionValuation,
    pub base_zero_rate: f64,
    pub quote_zero_rate: f64,
    /// All fields are expressed in the valuation's quote currency.
    pub quote_carry_greeks: CarryGreeks,
    /// All fields are expressed in the option's settlement currency.
    pub settlement_carry_greeks: CarryGreeks,
}

impl OptionMarket {
    /// Positive-volatility differential risk. Existing `value` still supports
    /// zero volatility; this API rejects it rather than choosing kink Greeks.
    ///
    /// Rate shocks change both F and discounting: F=S*exp((rq-rb)*T).
    /// Theta holds these effective flat rates and IV fixed as time elapses;
    /// it is neither a frozen-forward theta nor a calibrated-surface roll.
    pub fn risk(&self, option: &EuropeanOption, volatility: f64, signed_contracts: f64) -> Result<OptionRisk, OptionError> {
        positive("risk volatility", volatility)?;
        let time = self.time_to_expiry_years();
        positive("risk standard deviation", volatility * time.sqrt())?;
        let valuation = self.value(option, volatility, signed_contracts)?;
        let base_zero_rate = checked("effective base zero rate", -self.carry().base_discount().ln() / time)?;
        let quote_zero_rate = checked("effective quote zero rate", -self.carry().quote_discount().ln() / time)?;
        let pv = valuation.quote_value.amount();
        let forward_delta_value = checked("forward times option delta", self.forward() * valuation.quote_forward_greeks.delta)?;
        let quote_carry_greeks = CarryGreeks::checked(
            quote_zero_rate * pv - (quote_zero_rate - base_zero_rate) * forward_delta_value - volatility * valuation.quote_forward_greeks.vega / (2.0 * time),
            -time * forward_delta_value,
            time * (forward_delta_value - pv),
        )?;
        // Spot is fixed under these time/rate derivatives, so V_base=V_quote/S
        // divides all three by S. Spot delta/gamma still use quotient Greeks.
        let settlement_carry_greeks = match option.settlement() {
            OptionSettlement::Quote => quote_carry_greeks,
            OptionSettlement::Base => {
                let spot = self.spot().price();
                CarryGreeks::checked(quote_carry_greeks.theta_per_year / spot, quote_carry_greeks.base_rho / spot, quote_carry_greeks.quote_rho / spot)?
            }
        };
        Ok(OptionRisk {
            model_version: 1,
            pair: self.spot().pair().clone(),
            valuation,
            base_zero_rate,
            quote_zero_rate,
            quote_carry_greeks,
            settlement_carry_greeks,
        })
    }
}

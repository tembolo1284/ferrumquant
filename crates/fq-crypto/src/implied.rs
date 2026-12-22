//! One-contract implied volatility, reusing fq-core's safeguarded solver.
//! Premium includes the contract multiplier and may be in base or quote.

use fq_core::math::{OptionType, shifted_black_implied_vol};

use crate::{EuropeanOption, Money, OptionError, OptionMarket, checked, positive};

pub fn implied_volatility(option: &EuropeanOption, market: &OptionMarket, premium: &Money, max_volatility: f64) -> Result<f64, OptionError> {
    market.check_option(option)?;
    positive("IV search bound", max_volatility)?;
    if premium.amount() < 0.0 {
        return Err(OptionError::Invalid("premium must be nonnegative and for one long contract"));
    }
    let quote_price = if premium.currency() == market.spot().pair().quote() {
        premium.amount()
    } else if premium.currency() == market.spot().pair().base() {
        checked("premium conversion", premium.amount() * market.spot().price())?
    } else {
        return Err(OptionError::Invalid("premium currency is outside the option pair"));
    };
    let scale = positive("one-contract discount scale", option.base_units_per_contract() * market.carry().quote_discount())?;
    let price = checked("normalized premium", quote_price / scale)?;
    let lower = (option.kind().sign() * (market.forward() - option.strike())).max(0.0);
    let upper = match option.kind() {
        OptionType::Call => market.forward(),
        OptionType::Put => option.strike(),
    };
    let tolerance = 32.0 * f64::EPSILON * upper.max(1.0);
    if price < lower - tolerance || price >= upper {
        return Err(OptionError::Invalid("premium is outside finite-volatility bounds"));
    }
    // At the lower bound, return the minimum compatible volatility. Tiny
    // prices within this floating-point tolerance cannot identify a unique IV.
    if (price - lower).abs() <= tolerance {
        return Ok(0.0);
    }
    Ok(shifted_black_implied_vol(option.kind(), market.forward(), option.strike(), market.time_to_expiry_years(), 0.0, price, max_volatility)?)
}

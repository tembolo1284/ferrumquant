//! Prepare immutable instrument snapshots for the shared European model.
use crate::{Error, Estimate, EuropeanForward, McConfig, Pricer};
use fq_commod_core::{CommodError, ContractMonth, FuturesCurve, FuturesOption, Hub};
use fq_core::time::{Date, DayCount};
use fq_fx::{Currency, CurrencyPair, FxError, FxMarket, FxVanilla, PremiumCurrency};
use fq_rates::curve::DiscountCurve;
use thiserror::Error as ThisError;

#[derive(Debug, Clone, PartialEq, ThisError)]
pub enum InstrumentError {
    #[error(transparent)]
    Engine(#[from] Error),
    #[error(transparent)]
    Commodity(#[from] CommodError),
    #[error(transparent)]
    Fx(#[from] FxError),
    #[error("futures date {futures} differs from discount date {discount}")]
    ReferenceDate { futures: Date, discount: Date },
    #[error("option pair {option} differs from market pair {market}")]
    PairMismatch { option: CurrencyPair, market: CurrencyPair },
    #[error("instrument batch contains different valuation dates")]
    MixedValuationDates,
    #[error("invalid position or scaled amount")]
    Position,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Denomination {
    /// Hub supplies physical units; the core futures curve has no currency field.
    Commodity {
        hub: Hub,
        contract: ContractMonth,
    },
    Fx {
        pair: CurrencyPair,
        spot: f64,
        premium: PremiumCurrency,
    },
}

/// Owns resolved inputs, not references to live market data.
#[derive(Debug, Clone)]
pub struct PreparedOption {
    model: EuropeanForward,
    quantity: f64,
    valuation_date: Date,
    expiry: Date,
    payment_date: Date,
    denomination: Denomination,
}

impl PreparedOption {
    pub fn futures_with_vol(
        option: &FuturesOption,
        futures: &FuturesCurve,
        discount: &DiscountCurve,
        volatility: f64,
        day_count: DayCount,
        position: f64,
    ) -> Result<Self, InstrumentError> {
        // Public FuturesOption fields can bypass its constructor; revalidate them.
        let option = FuturesOption::new(option.kind, option.contract, option.strike, option.expiry, option.quantity)?;

        if futures.reference_date() != discount.reference_date() {
            return Err(InstrumentError::ReferenceDate { futures: futures.reference_date(), discount: discount.reference_date() });
        }

        let expiry_time = option.time_to_expiry(futures.reference_date(), day_count)?;

        let model = EuropeanForward {
            forward: futures.price(option.contract)?,
            strike: option.strike,
            discount: discount.discount(option.expiry).map_err(CommodError::from)?,
            volatility,
            expiry: expiry_time,
            kind: option.kind,
        };
        model.validate()?;

        let quantity = quantity(option.quantity, position)?;

        Ok(Self {
            model,
            quantity,
            valuation_date: futures.reference_date(),
            expiry: option.expiry,
            payment_date: option.expiry,
            denomination: Denomination::Commodity { hub: futures.hub().clone(), contract: option.contract },
        })
    }

    pub fn fx_with_vol(option: &FxVanilla, market: &FxMarket, volatility: f64, position: f64) -> Result<Self, InstrumentError> {
        if option.pair() != market.pair() {
            return Err(InstrumentError::PairMismatch { option: option.pair(), market: market.pair() });
        }

        let slice = option.slice(market)?;
        let model = EuropeanForward {
            forward: slice.forward,
            strike: option.strike(),
            discount: slice.discount_quote,
            volatility,
            expiry: slice.time_to_expiry,
            kind: option.kind(),
        };
        model.validate()?;

        let quantity = quantity(option.notional_base(), position)?;

        Ok(Self {
            model,
            quantity,
            valuation_date: market.trade_date(),
            expiry: option.expiry(),
            payment_date: option.delivery(),
            denomination: Denomination::Fx { pair: option.pair(), spot: slice.spot, premium: option.premium_currency() },
        })
    }

    pub fn model(&self) -> EuropeanForward {
        self.model
    }

    pub fn quantity(&self) -> f64 {
        self.quantity
    }

    pub fn valuation_date(&self) -> Date {
        self.valuation_date
    }

    pub fn expiry(&self) -> Date {
        self.expiry
    }

    pub fn payment_date(&self) -> Date {
        self.payment_date
    }

    pub fn denomination(&self) -> &Denomination {
        &self.denomination
    }

    pub fn analytic_quote_pv(&self) -> Result<f64, InstrumentError> {
        let value = self.model.analytic_price()? * self.quantity;
        if value.is_finite() { Ok(value) } else { Err(InstrumentError::Position) }
    }
}

fn quantity(base: f64, position: f64) -> Result<f64, InstrumentError> {
    let value = base * position;
    if !position.is_finite() || !value.is_finite() {
        return Err(InstrumentError::Position);
    }
    Ok(value)
}

#[derive(Debug, Clone, Copy)]
pub struct AmountEstimate {
    pub value: f64,
    pub standard_error: f64,
}

impl AmountEstimate {
    fn checked(value: f64, standard_error: f64) -> Result<Self, InstrumentError> {
        if !value.is_finite() || !standard_error.is_finite() || standard_error < 0.0 {
            return Err(InstrumentError::Position);
        }
        Ok(Self { value, standard_error })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FxAmounts {
    pub quote_currency: Currency,
    pub base_currency: Currency,
    pub base: AmountEstimate,
    pub premium_currency: Currency,
    pub premium: AmountEstimate,
}

#[derive(Debug, Clone)]
pub struct InstrumentEstimate {
    pub instrument: PreparedOption,
    pub per_unit: Estimate,
    /// Commodity quote-value units or FX quote currency, with quantity applied once.
    pub quote: AmountEstimate,
    pub fx: Option<FxAmounts>,
}

impl Pricer {
    pub fn price_instruments(&mut self, options: &[PreparedOption], config: McConfig) -> Result<Vec<InstrumentEstimate>, InstrumentError> {
        if options.is_empty() || options.len() > 256 {
            return Err(Error::Invalid("batch size must be 1..256").into());
        }

        let date = options[0].valuation_date;
        if options.iter().any(|o| o.valuation_date != date) {
            return Err(InstrumentError::MixedValuationDates);
        }

        let input: Vec<_> = options.iter().map(|o| o.model).collect();
        let rows = self.price_batch(&input, config)?;

        options
            .iter()
            .zip(rows)
            .map(|(o, r)| {
                let quote = AmountEstimate::checked(r.price * o.quantity, r.standard_error * o.quantity.abs())?;

                let fx = match o.denomination {
                    Denomination::Commodity { .. } => None,
                    Denomination::Fx { pair, spot, premium } => {
                        let base = AmountEstimate::checked(quote.value / spot, quote.standard_error / spot)?;

                        let (premium_currency, premium) = match premium {
                            PremiumCurrency::Base => (pair.base(), base),
                            PremiumCurrency::Quote => (pair.quote(), quote),
                        };

                        Some(FxAmounts { quote_currency: pair.quote(), base_currency: pair.base(), base, premium_currency, premium })
                    }
                };

                Ok(InstrumentEstimate { instrument: o.clone(), per_unit: r, quote, fx })
            })
            .collect()
    }
}

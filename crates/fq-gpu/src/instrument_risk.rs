//! Quote-unit risk on immutable prepared snapshots. Quantity is applied once.
use crate::instruments::{
    AmountEstimate, Denomination, InstrumentError, PreparedOption,
};
use crate::risk::{Measure, RiskEstimate, RiskRequest};
use crate::{Error, McConfig, Pricer};

#[derive(Debug, Clone, Copy)]
pub enum InstrumentMeasure {
    Forward(Measure),
    /// FX quote-PV derivative with curves and decimal volatility held fixed.
    FrozenCarrySpotDelta {
        spot_bump: f64,
    },
}

#[derive(Debug, Clone)]
pub struct InstrumentRiskRequest {
    pub instrument: PreparedOption,
    pub measure: InstrumentMeasure,
}

#[derive(Debug, Clone)]
pub struct InstrumentRiskEstimate {
    pub request: InstrumentRiskRequest,
    pub per_unit: RiskEstimate,
    /// Commodity quote-value units or FX quote currency. No premium conversion.
    pub quote: AmountEstimate,
}

impl Pricer {
    pub fn risk_instruments(
        &mut self,
        requests: &[InstrumentRiskRequest],
        config: McConfig,
    ) -> Result<Vec<InstrumentRiskEstimate>, InstrumentError> {
        if requests.is_empty() || requests.len() > 256 {
            return Err(Error::Invalid("batch size must be 1..256").into());
        }

        let date = requests[0].instrument.valuation_date();
        if requests.iter().any(|r| r.instrument.valuation_date() != date) {
            return Err(InstrumentError::MixedValuationDates);
        }

        let mut input = Vec::with_capacity(requests.len());
        let mut factors = Vec::with_capacity(requests.len());

        for r in requests {
            let o = r.instrument.model();

            let (measure, factor) = match r.measure {
                InstrumentMeasure::Forward(measure) => (measure, 1.0),
                InstrumentMeasure::FrozenCarrySpotDelta { spot_bump } => {
                    let Denomination::Fx { spot, .. } =
                        r.instrument.denomination()
                    else {
                        return Err(
                            Error::Invalid("spot delta requires an FX snapshot").into()
                        );
                    };

                    if !spot_bump.is_finite()
                        || spot_bump <= 0.0
                        || spot - spot_bump <= 0.0
                        || (spot + spot_bump).to_bits() == spot.to_bits()
                        || (spot - spot_bump).to_bits() == spot.to_bits()
                    {
                        return Err(Error::Invalid("invalid absolute spot bump").into());
                    }

                    let carry = o.forward / spot;
                    if !carry.is_finite() || carry <= 0.0 {
                        return Err(Error::Numerical.into());
                    }

                    (Measure::ForwardDelta { bump: spot_bump * carry }, carry)
                }
            };

            input.push(RiskRequest { option: o, measure });
            factors.push(factor);
        }

        let rows = self.risk_batch(&input, config)?;

        requests
            .iter()
            .zip(rows)
            .zip(factors)
            .map(|((r, mut row), factor)| {
                row.value *= factor;
                row.standard_error *= factor.abs();

                let quantity = r.instrument.quantity();
                let value = row.value * quantity;
                let standard_error = row.standard_error * quantity.abs();

                if !row.value.is_finite()
                    || !row.standard_error.is_finite()
                    || !value.is_finite()
                    || !standard_error.is_finite()
                {
                    return Err(InstrumentError::Position);
                }

                Ok(InstrumentRiskEstimate {
                    request: r.clone(),
                    per_unit: row,
                    quote: AmountEstimate { value, standard_error },
                })
            })
            .collect()
    }
}

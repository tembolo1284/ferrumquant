//! Scenario economics for long spot plus a short LINEAR derivative.
//!
//! Initial base inventory q0 becomes qT = q0 / DF_base under the supplied
//! deterministic yield assumption. The hedge is sized to qT. DF_base = 1
//! represents inventory held without lending. The modeled spot purchase and
//! entry costs are financed; financing is paid at the horizon.
//!
//! Interim margin cashflows, collateral funding, default, lot rounding, and
//! liquidation are outside this model. Annualized returns use financed
//! principal, not margin/equity. These reports do not authorize execution.

use crate::{AssetPair, CarryFactors, ContractKind, ContractSpec, CryptoError, FundingRate, Money, Payoff, SpotQuote, StrategyCosts, checked, positive};

const MILLIS_PER_YEAR: f64 = 365.0 * 86_400_000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct CarryReport {
    pub model_version: u32,
    pub instrument_id: String,
    pub specification_version: u64,
    pub pair: AssetPair,
    pub kind: ContractKind,
    pub as_of_unix_ms: u64,
    pub horizon_unix_ms: u64,
    pub base_units_bought: f64,
    pub base_units_at_exit: f64,
    pub signed_hedge_contracts: f64,
    pub assumed_exit_spot: f64,
    pub assumed_exit_hedge: f64,
    pub funding_assumption: Option<FundingRate>,
    pub funding_notional_price: Option<f64>,
    pub financed_principal: Money,
    /// Includes the value of any modeled base-asset yield.
    pub spot_and_yield_pnl: Money,
    pub hedge_pnl: Money,
    pub funding_cashflow: Money,
    /// Spot/yield P&L + hedge P&L + funding, before costs/financing.
    pub gross_pnl: Money,
    pub entry_costs: Money,
    pub exit_costs: Money,
    pub financing_cost: Money,
    pub net_pnl: Money,
    /// Net P&L / financed principal / ACT/365F horizon. Not an equity ROE.
    pub simple_annualized_net_return: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CashAndCarry {
    spot: SpotQuote,
    hedge: ContractSpec,
    hedge_entry_price: f64,
    initial_base_units: f64,
}

impl CashAndCarry {
    pub fn new(spot: SpotQuote, hedge: ContractSpec, hedge_entry_price: f64, hedge_as_of_unix_ms: u64, initial_base_units: f64) -> Result<Self, CryptoError> {
        if spot.pair() != hedge.pair() {
            return Err(CryptoError::PairMismatch { expected: spot.pair().clone(), actual: hedge.pair().clone() });
        }
        if spot.as_of_unix_ms() != hedge_as_of_unix_ms {
            return Err(CryptoError::TimestampMismatch { expected: spot.as_of_unix_ms(), actual: hedge_as_of_unix_ms });
        }
        if hedge.payoff() != Payoff::Linear {
            return Err(CryptoError::Invalid("cash-and-carry reports require a linear hedge"));
        }
        positive("hedge entry price", hedge_entry_price)?;
        positive("initial base units", initial_base_units)?;
        Ok(Self { spot, hedge, hedge_entry_price, initial_base_units })
    }

    /// Assumes the spot liquidation price equals the future's settlement
    /// price. Quote/settlement basis and interim margin funding need their
    /// own scenarios. Financing horizon must equal the contract's expiry.
    pub fn dated_report(&self, carry: &CarryFactors, costs: StrategyCosts, settlement_price: f64) -> Result<CarryReport, CryptoError> {
        let ContractKind::DatedFuture { expiry_unix_ms } = self.hedge.kind() else {
            return Err(CryptoError::Invalid("dated report requires a dated future"));
        };
        if expiry_unix_ms != carry.expiry_unix_ms() {
            return Err(CryptoError::Invalid("financing horizon must equal futures expiry"));
        }
        self.report(carry, costs, settlement_price, settlement_price, None)
    }

    /// Constant-rate/notional funding projection. Exit spot and perpetual
    /// prices are separate so basis widening/convergence remains visible.
    /// The supplied funding notional price is held constant over the horizon.
    pub fn perpetual_report(
        &self,
        carry: &CarryFactors,
        costs: StrategyCosts,
        exit_spot: f64,
        exit_perpetual: f64,
        funding: FundingRate,
        funding_notional_price: f64,
    ) -> Result<CarryReport, CryptoError> {
        if self.hedge.kind() != ContractKind::Perpetual {
            return Err(CryptoError::Invalid("perpetual report requires a perpetual hedge"));
        }
        if funding.as_of_unix_ms() != self.spot.as_of_unix_ms() {
            return Err(CryptoError::TimestampMismatch { expected: self.spot.as_of_unix_ms(), actual: funding.as_of_unix_ms() });
        }
        positive("funding notional price", funding_notional_price)?;
        self.report(carry, costs, exit_spot, exit_perpetual, Some((funding, funding_notional_price)))
    }

    fn report(
        &self,
        carry: &CarryFactors,
        costs: StrategyCosts,
        exit_spot: f64,
        exit_hedge: f64,
        funding: Option<(FundingRate, f64)>,
    ) -> Result<CarryReport, CryptoError> {
        // Also validates pair/as-of compatibility with financing inputs.
        carry.forward_price(&self.spot)?;
        positive("exit spot price", exit_spot)?;
        positive("exit hedge price", exit_hedge)?;
        let quote = self.spot.pair().quote();
        let money = |amount| Money::new(amount, quote.clone());
        let base_at_exit = positive("base units at exit", self.initial_base_units / carry.base_discount())?;
        let contracts = -positive("hedge contracts", base_at_exit / self.hedge.multiplier())?;
        let spot_entry = self.spot.value(self.initial_base_units)?;
        let spot_exit = money(checked("spot exit notional", base_at_exit * exit_spot)?)?;
        let hedge_entry = self.hedge.quote_notional(contracts, self.hedge_entry_price)?;
        let hedge_exit = self.hedge.quote_notional(contracts, exit_hedge)?;
        let entry_costs = checked("entry costs", costs.spot_entry.charge(&spot_entry)?.amount() + costs.hedge_entry.charge(&hedge_entry)?.amount())?;
        let exit_costs = checked("exit costs", costs.spot_exit.charge(&spot_exit)?.amount() + costs.hedge_exit.charge(&hedge_exit)?.amount())?;
        let principal = positive("financed principal", spot_entry.amount() + entry_costs)?;
        let financing_cost = checked("financing cost", principal * (1.0 / carry.quote_discount() - 1.0))?;
        let spot_pnl = checked("spot and yield P&L", spot_exit.amount() - spot_entry.amount())?;
        let hedge_pnl = self.hedge.pnl(contracts, self.hedge_entry_price, exit_hedge)?;
        let elapsed = carry.expiry_unix_ms() - carry.as_of_unix_ms();
        let funding_cashflow = match funding {
            Some((rate, price)) => rate.accrue_constant(&self.hedge, contracts, price, elapsed)?,
            None => money(0.0)?,
        };
        let gross = checked("gross carry P&L", spot_pnl + hedge_pnl.amount() + funding_cashflow.amount())?;
        let net = checked("net carry P&L", gross - entry_costs - exit_costs - financing_cost)?;
        let annualized = checked("annualized net return", (net / principal) / (elapsed as f64 / MILLIS_PER_YEAR))?;
        Ok(CarryReport {
            model_version: 1,
            instrument_id: self.hedge.instrument_id().into(),
            specification_version: self.hedge.specification_version(),
            pair: self.spot.pair().clone(),
            kind: self.hedge.kind(),
            as_of_unix_ms: self.spot.as_of_unix_ms(),
            horizon_unix_ms: carry.expiry_unix_ms(),
            base_units_bought: self.initial_base_units,
            base_units_at_exit: base_at_exit,
            signed_hedge_contracts: contracts,
            assumed_exit_spot: exit_spot,
            assumed_exit_hedge: exit_hedge,
            funding_assumption: funding.map(|(rate, _)| rate),
            funding_notional_price: funding.map(|(_, price)| price),
            financed_principal: money(principal)?,
            spot_and_yield_pnl: money(spot_pnl)?,
            hedge_pnl,
            funding_cashflow,
            gross_pnl: money(gross)?,
            entry_costs: money(entry_costs)?,
            exit_costs: money(exit_costs)?,
            financing_cost: money(financing_cost)?,
            net_pnl: money(net)?,
            simple_annualized_net_return: annualized,
        })
    }
}

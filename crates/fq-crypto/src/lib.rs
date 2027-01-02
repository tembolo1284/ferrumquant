//! Crypto instrument economics with explicit units and settlement currencies.
//!
//! Spot prices are quote units per base unit. A linear contract's multiplier
//! is base units per contract; an inverse contract's is quote units per
//! contract. Signed analytical quantities are contract counts, not venue API
//! order amounts. Venue mappings must perform that conversion explicitly.
//!
//! [`CarryFactors`] reuses the existing rates curves, [`BasisReport`] measures
//! observed dated-futures basis, and [`FundingRate`] calculates explicitly
//! specified funding scenarios. No venue funding schedule or stablecoin peg
//! is assumed. Quote timestamps and specification versions remain visible.
//!
//! Values here are checked `f64` analytics. Authoritative quantities, cash,
//! fees, rounding, lot/tick rules, margin, and admission remain the caller's
//! responsibility at the exact-amount boundary. These functions neither post
//! accounting events nor issue approvals. Collateral valuation uses explicit
//! scenario inputs. Eligibility and reservations remain account policy.
//!
//! ```
//! use fq_crypto::{Asset, AssetPair, ContractKind, ContractSpec, Payoff};
//!
//! let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
//! let contract = ContractSpec::new(
//!     "paper:BTCUSD:perpetual", 1, pair,
//!     ContractKind::Perpetual, Payoff::Inverse, 10.0,
//! )?;
//! // 100 contracts * 10 USD/contract, from 10,000 to 12,000 USD/BTC.
//! let pnl = contract.pnl(100.0, 10_000.0, 12_000.0)?;
//! assert_eq!(pnl.currency().code(), "BTC");
//! assert!((pnl.amount() - 1.0 / 60.0).abs() < 1e-12);
//! # Ok::<(), fq_crypto::CryptoError>(())
//! ```
//!
//! Convention references (venue adapters must check their current specs):
//! - <https://support.deribit.com/hc/en-us/articles/31424938981533-Inverse-Futures>
//! - <https://support.deribit.com/hc/en-us/articles/31424939178397-Funding-Specifications>

use std::fmt;

use fq_core::time::{Date, DateError};
use thiserror::Error;

pub mod basis_risk;
pub mod carry;
pub mod carry_replay;
pub mod collateral;
pub mod costs;
pub mod economics;
pub mod financing;
pub mod forward_fit;
pub mod forward_quote_risk;
pub mod funding_schedule;
pub mod funding_valuation;
pub mod implied;
pub mod input_scenario;
pub mod inverse_iv;
pub mod margin_liquidity;
pub mod market_inputs;
pub mod market_strip;
pub mod option_book;
pub mod option_book_risk;
pub mod option_chain;
pub mod option_market;
pub mod option_pnl;
pub mod option_portfolio;
pub mod option_quote;
pub mod option_quote_risk;
pub mod option_risk;
pub mod option_settlement;
pub mod options;
pub mod quote_anchor_risk;
pub mod relative_value;
pub mod scenario;
pub mod smile;
pub mod smooth_smile;
pub mod strike_holdout;
pub mod surface;
pub mod surface_basis;
pub mod surface_fit;
pub mod surface_scenario;
pub mod variation_margin;

pub use basis_risk::{BasisBucket, BasisRisk, BasisShock, QuoteDifferences, Repricing};
pub use carry::{CarryReport, CashAndCarry};
pub use carry_replay::{CarryReplay, CarryTrade, replay_carry};
pub use collateral::{CollateralCoverage, CollateralLine, CollateralLot, CollateralReport, CollateralTerms, collateral_coverage};
pub use costs::{ExecutionCosts, StrategyCosts};
pub use economics::{BasisReport, CarryFactors, FundingRate, FundingRateSource, SpotQuote};
pub use financing::{FinancingCurve, RateConvention, RateNode, financed_carry};
pub use forward_fit::{ForwardCalibration, ForwardFitLine, fit_forward_snapshot};
pub use forward_quote_risk::{ForwardQuoteRisk, ForwardQuoteSensitivity, forward_quote_risk};
pub use funding_schedule::{FundingCashflow, FundingEvent, FundingSchedule};
pub use funding_valuation::{FundingReport, ValuedFundingCashflow, value_funding};
pub use implied::implied_volatility;
pub use input_scenario::{InputBookValue, InputScenario, InputScenarioReport, InputScenarioResult, run_input_scenarios};
pub use inverse_iv::{InverseCheck, InverseTick, check_inverse_iv};
pub use margin_liquidity::{CashPath, LiquidityReport, LiquidityStep, LiquidityTerms, margin_liquidity};
pub use market_inputs::{BidAsk, ObservationTimes, PriceObservation, QuoteInstrument, QuoteWindow};
pub use market_strip::{ForwardQuote, MarketStrip};
pub use option_book::{SurfaceBookValue, SurfacePosition, value_option_book};
pub use option_book_risk::{ExpiryRisk, OptionBookRisk, risk_option_book};
pub use option_chain::{ChainIssue, ChainSide, OptionChain, ParityBand, calibrate_option_chain};
pub use option_market::{OptionGreeks, OptionMarket, OptionValuation};
pub use option_pnl::{ExpiryPnl, OptionCashEvent, OptionEntry, expiry_pnl};
pub use option_portfolio::{OptionPortfolioValue, OptionPosition, value_option_portfolio};
pub use option_quote::{ChainRow, IvOutcome, IvPoint, OptionIvReport, OptionQuote, PremiumUnit, ZeroBidPolicy, calibrate_option_quote};
pub use option_quote_risk::{PremiumBucket, PremiumBump, PremiumDirection, PremiumFit, PremiumRisk, PremiumRiskError, PremiumShock, risk_option_premiums};
pub use option_risk::{CarryGreeks, OptionRisk};
pub use option_settlement::{ExpiryFixing, OptionCashflow, SettlementPv};
pub use options::{EuropeanOption, OptionError, OptionSettlement, OptionType};
pub use quote_anchor_risk::{AnchorRateBucket, AnchorRateScenario, QuoteAnchorRisk, quote_anchor_risk};
pub use relative_value::{RelativeBand, RelativeClass, RelativeError, RelativeMark, RelativeShock, RelativeValue, RelativeView, strike_relative_value};
pub use scenario::{Scenario, ScenarioResult, run_scenarios};
pub use smile::VolSmile;
pub use smooth_smile::{SmileBasis, SmileResidual, SmoothSmile, StrikeRegion, WingPolicy, WingedSmile, fit_smooth_smile};
pub use strike_holdout::{StrikeScore, score_unseen_strike};
pub use surface::{SurfaceSlice, VolSurface};
pub use surface_basis::{BasisSelection, BasisTrial, refit_prior_basis, select_surface_basis};
pub use surface_fit::{ExpiryFit, SurfaceFit, SurfaceFitError, SurfaceInput, SurfaceNode, SurfaceWeights, fit_option_surface};
pub use surface_scenario::{IsolatedMoveError, SurfaceAttribution, SurfaceLegPnl, SurfaceMove, SurfaceScenario, run_surface_scenario};
pub use variation_margin::{
    FillEffect, FuturesFill, FuturesPosition, MarginEvent, PositionReport, SettlementMark, VariationCashflow, VariationReport, position_margin,
    variation_margin,
};

#[derive(Debug, Clone, PartialEq, Error)]
pub enum CryptoError {
    #[error("invalid input: {0}")]
    Invalid(&'static str),
    #[error("invalid asset code '{0}': expected 1..=16 uppercase ASCII letters/digits")]
    AssetCode(String),
    #[error("{field} has invalid value {value}")]
    Number { field: &'static str, value: f64 },
    #[error("non-finite or unrepresentable result while calculating {0}")]
    Arithmetic(&'static str),
    #[error("pair mismatch: expected {expected}, got {actual}")]
    PairMismatch { expected: AssetPair, actual: AssetPair },
    #[error("currency {currency} is not in {pair}")]
    CurrencyNotInPair { currency: Asset, pair: AssetPair },
    #[error("quote timestamps differ: expected {expected} ms, got {actual} ms")]
    TimestampMismatch { expected: u64, actual: u64 },
    #[error("expiry {expiry} ms must be after valuation {valuation} ms")]
    Expired { expiry: u64, valuation: u64 },
    #[error("curve reference dates differ: {base} and {quote}")]
    CurveReference { base: Date, quote: Date },
    #[error("valuation date {valuation} precedes curve reference {reference}")]
    BeforeCurveReference { valuation: Date, reference: Date },
    #[error(transparent)]
    Date(#[from] DateError),
}

/// A caller-normalized currency/asset code. BTC, USD, USDC, and USDT are
/// distinct; aliases such as BTC/XBT need an external registry mapping.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Asset(String);

impl Asset {
    pub fn new(code: impl Into<String>) -> Result<Self, CryptoError> {
        let code = code.into();
        if code.is_empty() || code.len() > 16 || !code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            return Err(CryptoError::AssetCode(code));
        }
        Ok(Self(code))
    }

    pub fn code(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Asset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// A price is always `quote / base`, irrespective of payout style.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetPair {
    base: Asset,
    quote: Asset,
}

impl AssetPair {
    pub fn new(base: Asset, quote: Asset) -> Result<Self, CryptoError> {
        if base == quote {
            return Err(CryptoError::Invalid("base and quote must differ"));
        }
        Ok(Self { base, quote })
    }

    pub fn base(&self) -> &Asset {
        &self.base
    }

    pub fn quote(&self) -> &Asset {
        &self.quote
    }
}

impl fmt::Display for AssetPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.base, self.quote)
    }
}

/// A signed analytical amount with a required denomination.
#[derive(Debug, Clone, PartialEq)]
pub struct Money {
    amount: f64,
    currency: Asset,
}

impl Money {
    pub fn new(amount: f64, currency: Asset) -> Result<Self, CryptoError> {
        finite("amount", amount)?;
        Ok(Self { amount, currency })
    }

    pub fn amount(&self) -> f64 {
        self.amount
    }

    pub fn currency(&self) -> &Asset {
        &self.currency
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Payoff {
    /// Multiplier in base units/contract; P&L settles in quote currency.
    Linear,
    /// Multiplier in quote units/contract; P&L settles in base currency.
    Inverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContractKind {
    /// Exact UTC expiry, measured in milliseconds since the Unix epoch.
    DatedFuture {
        expiry_unix_ms: u64,
    },
    Perpetual,
}

/// Versioned analytical product specification. Identity is supplied by the
/// caller's registry; this label does not establish equivalence across venues.
/// Quanto and other third-currency settlements are not represented here.
#[derive(Debug, Clone, PartialEq)]
pub struct ContractSpec {
    instrument_id: String,
    specification_version: u64,
    pair: AssetPair,
    kind: ContractKind,
    payoff: Payoff,
    multiplier: f64,
}

impl ContractSpec {
    pub fn new(
        instrument_id: impl Into<String>,
        specification_version: u64,
        pair: AssetPair,
        kind: ContractKind,
        payoff: Payoff,
        multiplier: f64,
    ) -> Result<Self, CryptoError> {
        let instrument_id = instrument_id.into();
        if instrument_id.is_empty() || instrument_id.len() > 256 || instrument_id.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(CryptoError::Invalid("instrument identity must be 1..=256 bytes without whitespace/control characters"));
        }
        if specification_version == 0 {
            return Err(CryptoError::Invalid("specification version must be positive"));
        }
        if matches!(kind, ContractKind::DatedFuture { expiry_unix_ms: 0 }) {
            return Err(CryptoError::Invalid("dated future expiry must be positive"));
        }
        positive("contract multiplier", multiplier)?;
        Ok(Self { instrument_id, specification_version, pair, kind, payoff, multiplier })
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

    pub fn kind(&self) -> ContractKind {
        self.kind
    }

    pub fn payoff(&self) -> Payoff {
        self.payoff
    }

    pub fn multiplier(&self) -> f64 {
        self.multiplier
    }

    pub fn settlement_currency(&self) -> &Asset {
        match self.payoff {
            Payoff::Linear => self.pair.quote(),
            Payoff::Inverse => self.pair.base(),
        }
    }

    /// Mark-to-entry P&L in settlement currency, before fees/funding.
    /// For settled futures, use the latest settlement basis to obtain only
    /// the unbooked change. This is not a discounted forward contract NPV.
    pub fn pnl(&self, signed_contracts: f64, entry_price: f64, exit_price: f64) -> Result<Money, CryptoError> {
        positive("entry price", entry_price)?;
        positive("exit price", exit_price)?;
        let units = self.signed_units(signed_contracts)?;
        let value = match self.payoff {
            Payoff::Linear => units * (exit_price - entry_price),
            Payoff::Inverse => units / entry_price - units / exit_price,
        };
        Money::new(checked("contract P&L", value)?, self.settlement_currency().clone())
    }

    /// Signed quote-currency exposure at a supplied price, not a margin
    /// requirement. A short produces a negative amount.
    pub fn quote_notional(&self, signed_contracts: f64, price: f64) -> Result<Money, CryptoError> {
        positive("notional price", price)?;
        let units = self.signed_units(signed_contracts)?;
        let value = match self.payoff {
            Payoff::Linear => units * price,
            Payoff::Inverse => units,
        };
        Money::new(checked("quote notional", value)?, self.pair.quote().clone())
    }

    /// Signed exposure expressed in settlement currency at a supplied price.
    pub fn settlement_notional(&self, signed_contracts: f64, price: f64) -> Result<Money, CryptoError> {
        positive("notional price", price)?;
        let units = self.signed_units(signed_contracts)?;
        let value = match self.payoff {
            Payoff::Linear => units * price,
            Payoff::Inverse => units / price,
        };
        Money::new(checked("settlement notional", value)?, self.settlement_currency().clone())
    }

    fn signed_units(&self, signed_contracts: f64) -> Result<f64, CryptoError> {
        finite("signed contract count", signed_contracts)?;
        checked("contract units", signed_contracts * self.multiplier)
    }
}

pub(crate) fn finite(field: &'static str, value: f64) -> Result<f64, CryptoError> {
    if value.is_finite() { Ok(value) } else { Err(CryptoError::Number { field, value }) }
}

pub(crate) fn positive(field: &'static str, value: f64) -> Result<f64, CryptoError> {
    if value.is_finite() && value > 0.0 { Ok(value) } else { Err(CryptoError::Number { field, value }) }
}

pub(crate) fn checked(operation: &'static str, value: f64) -> Result<f64, CryptoError> {
    if value.is_finite() { Ok(value) } else { Err(CryptoError::Arithmetic(operation)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_abs_diff_eq;

    fn pair() -> AssetPair {
        AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair")
    }

    fn contract(payoff: Payoff, multiplier: f64) -> ContractSpec {
        ContractSpec::new("paper:BTCUSD", 1, pair(), ContractKind::Perpetual, payoff, multiplier).expect("contract")
    }

    #[test]
    fn asset_identity_requires_explicit_normalization() {
        for code in ["", "btc", " USD", "BTC/USD", "BΤC", "ABCDEFGHIJKLMNOPQ"] {
            assert!(Asset::new(code).is_err(), "{code}");
        }
        assert!(Asset::new("1INCH").is_ok());
        assert_ne!(Asset::new("USD").expect("asset"), Asset::new("USDC").expect("asset"));
        assert!(AssetPair::new(pair().base().clone(), pair().base().clone()).is_err());
    }

    #[test]
    fn invalid_specifications_are_rejected() {
        for multiplier in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(ContractSpec::new("id", 1, pair(), ContractKind::Perpetual, Payoff::Linear, multiplier).is_err());
        }
        for id in ["", " id", "id\n"] {
            assert!(ContractSpec::new(id, 1, pair(), ContractKind::Perpetual, Payoff::Linear, 1.0).is_err());
        }
        assert!(ContractSpec::new("id", 0, pair(), ContractKind::Perpetual, Payoff::Linear, 1.0).is_err());
        assert!(ContractSpec::new("id", 1, pair(), ContractKind::DatedFuture { expiry_unix_ms: 0 }, Payoff::Linear, 1.0).is_err());
    }

    #[test]
    fn linear_pnl_applies_multiplier_once() {
        let spec = contract(Payoff::Linear, 0.1);
        let pnl = spec.pnl(3.0, 60_000.0, 62_000.0).expect("P&L");
        assert_abs_diff_eq!(pnl.amount(), 600.0, epsilon = 1e-10);
        assert_eq!(pnl.currency().code(), "USD");
        assert_abs_diff_eq!(spec.quote_notional(3.0, 60_000.0).expect("notional").amount(), 18_000.0, epsilon = 1e-10);
    }

    #[test]
    fn inverse_reference_case_settles_in_coin() {
        let spec = contract(Payoff::Inverse, 10.0);
        let pnl = spec.pnl(100.0, 10_000.0, 12_000.0).expect("P&L");
        assert_eq!(pnl.currency().code(), "BTC");
        assert_abs_diff_eq!(pnl.amount(), 1.0 / 60.0, epsilon = 1e-14);
        assert_abs_diff_eq!(pnl.amount() * 12_000.0, 200.0, epsilon = 1e-10);
        assert_abs_diff_eq!(spec.quote_notional(100.0, 12_000.0).expect("notional").amount(), 1_000.0, epsilon = 1e-12);
        assert_abs_diff_eq!(spec.settlement_notional(100.0, 12_000.0).expect("notional").amount(), 1.0 / 12.0, epsilon = 1e-14);
    }

    #[test]
    fn pnl_and_notional_preserve_position_sign() {
        for payoff in [Payoff::Linear, Payoff::Inverse] {
            let spec = contract(payoff, 1.0);
            let long = spec.pnl(2.0, 100.0, 125.0).expect("long");
            let short = spec.pnl(-2.0, 100.0, 125.0).expect("short");
            assert_abs_diff_eq!(long.amount() + short.amount(), 0.0, epsilon = 1e-12);
            assert!(spec.quote_notional(-2.0, 100.0).expect("notional").amount() < 0.0);
            assert_abs_diff_eq!(spec.pnl(0.0, 100.0, 125.0).expect("flat").amount(), 0.0);
            assert_abs_diff_eq!(spec.pnl(2.0, 100.0, 100.0).expect("unchanged").amount(), 0.0);
        }
    }

    #[test]
    fn invalid_prices_positions_and_overflow_do_not_escape() {
        for payoff in [Payoff::Linear, Payoff::Inverse] {
            let spec = contract(payoff, 10.0);
            for price in [0.0, -1.0, f64::NAN, f64::INFINITY] {
                assert!(spec.pnl(1.0, price, 100.0).is_err());
                assert!(spec.pnl(1.0, 100.0, price).is_err());
                assert!(spec.quote_notional(1.0, price).is_err());
                assert!(spec.settlement_notional(1.0, price).is_err());
            }
            assert!(spec.pnl(f64::NAN, 100.0, 125.0).is_err());
            assert!(spec.pnl(f64::MAX, 100.0, 125.0).is_err());
        }
        assert!(Money::new(f64::NAN, pair().quote().clone()).is_err());
    }

    #[test]
    fn shared_types_are_send_sync() {
        fn assert_shareable<T: Send + Sync>() {}
        assert_shareable::<ContractSpec>();
        assert_shareable::<SpotQuote>();
        assert_shareable::<CarryFactors>();
        assert_shareable::<FundingRate>();
        assert_shareable::<BasisReport>();
    }
}

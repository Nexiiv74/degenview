//! A source and which of its markets: what decides the candle lengths, the stream and the request
//! a market is served by. Binance, Bybit, Bitget and Hyperliquid list perpetuals; every other source is spot.

use crate::exchange::Market;
use crate::market::bucket::FoldPlan;
use crate::market::natives::BINANCE_PERPETUAL;
use crate::{DataSource, Timeframe};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Listing {
    pub source: DataSource,
    pub market: Market,
    continuous_seconds: bool,
}

impl From<DataSource> for Listing {
    /// The source's spot markets.
    fn from(source: DataSource) -> Self {
        Self::new(source, Market::Spot)
    }
}

impl Listing {
    pub const BINANCE_PERPETUAL: Self = Self::new(DataSource::Binance, Market::Perpetual);

    /// The perpetual contracts with the native continuous 1-second candle feed.
    pub const BINANCE_PERPETUAL_SECONDS: Self = Self {
        continuous_seconds: true,
        ..Self::BINANCE_PERPETUAL
    };

    pub const BYBIT_PERPETUAL: Self = Self::new(DataSource::Bybit, Market::Perpetual);

    pub const BITGET_PERPETUAL: Self = Self::new(DataSource::Bitget, Market::Perpetual);

    pub const fn new(source: DataSource, market: Market) -> Self {
        Self {
            source,
            market,
            continuous_seconds: false,
        }
    }

    pub fn has_continuous_seconds(self) -> bool {
        self.continuous_seconds
    }

    /// The source's spot markets, as a constant.
    pub const fn spot(source: DataSource) -> Self {
        Self::new(source, Market::Spot)
    }

    /// As [`DataSource::natives`].
    pub fn natives(self) -> &'static [Timeframe] {
        match (self.source, self.market) {
            (DataSource::Binance, Market::Perpetual) if !self.continuous_seconds => {
                &BINANCE_PERPETUAL
            }
            _ => self.source.natives(),
        }
    }

    /// As [`DataSource::plan`].
    pub fn plan(self, timeframe: Timeframe) -> Option<FoldPlan> {
        FoldPlan::in_grid(self.source.grid(), timeframe, self.natives())
    }

    /// As [`DataSource::serves`].
    pub fn serves(self, timeframe: Timeframe) -> bool {
        match (self.source, self.market) {
            (DataSource::Binance, Market::Perpetual) => self.plan(timeframe).is_some(),
            _ => self.source.serves(timeframe),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InstrumentId;

    #[test]
    fn other_perpetual_venues_keep_their_own_listings() {
        for (source, expected) in [
            (DataSource::Bybit, Listing::BYBIT_PERPETUAL),
            (DataSource::Bitget, Listing::BITGET_PERPETUAL),
        ] {
            let listing = InstrumentId::new(source, "BTCUSDT.P").listing();
            assert_eq!(listing, expected);
        }
    }

    #[test]
    fn seconds_are_available_on_spot_and_the_supported_perpetuals() {
        let spot = InstrumentId::new(DataSource::Binance, "BTCUSDT").listing();
        let perp = InstrumentId::new(DataSource::Binance, "SOLUSDT.P").listing();
        assert_eq!(perp, Listing::BINANCE_PERPETUAL);
        assert!(spot.serves(Timeframe::SECOND_1));
        assert!(!perp.serves(Timeframe::SECOND_1));
        for symbol in ["BTCUSDT.P", "ETHUSDT.P"] {
            let listing = InstrumentId::new(DataSource::Binance, symbol).listing();
            assert_eq!(listing, Listing::BINANCE_PERPETUAL_SECONDS);
            assert!(listing.serves(Timeframe::parse("45s").unwrap()));
        }
        assert!(!perp.serves(Timeframe::parse("45s").unwrap()));
        let folded = Timeframe::parse("22m").unwrap();
        assert_eq!(perp.plan(folded), spot.plan(folded));
    }

    #[test]
    fn only_the_venues_with_perpetuals_read_a_symbol_as_one() {
        for source in DataSource::ALL {
            let listing = InstrumentId::new(source, "BTCUSDT.P").listing();
            let expected = match source {
                DataSource::Binance | DataSource::Bybit | DataSource::Bitget => Market::Perpetual,
                // Hyperliquid reads no suffix: any name that is not a spot pair's is a perpetual.
                DataSource::Hyperliquid => Market::Perpetual,
                _ => Market::Spot,
            };
            assert_eq!(listing.market, expected, "{source:?}");
        }
    }
}

//! The candles: when to fetch and refresh them, taking a fetch's answer, and switching the
//! market or timeframe.

use super::{
    CANDLE_LIMIT, MARKET_KEY, PreviewMarket, PreviewState, RECENTS_KEY, RECENTS_LIMIT,
    TIMEFRAME_KEY,
};
use crate::service::live::LiveFeed;
use crate::service::work_queue;
use crate::service::{self};
use degenview_market::error::ProviderError;
use degenview_market_core::market::history;
use degenview_market_core::market::live::LiveMark;
use degenview_market_core::{InstrumentId, Kline, Timeframe};
use eframe::egui;
use std::time::Instant;

impl PreviewState {
    pub(super) fn want_fetch(&self) -> bool {
        let key = (self.market.clone(), self.timeframe);
        self.fetched_for.as_ref() != Some(&key) && self.inbox.is_none()
    }

    pub(super) fn fetch(&mut self, ctx: &egui::Context) {
        // Unit tests draw the pane headlessly and must not touch the network.
        if cfg!(test) {
            self.fetched_for = Some((self.market.clone(), self.timeframe));
            return;
        }
        let market = self.market.clone();
        let timeframe = self.timeframe;
        let symbol = self.instrument().venue_symbol();
        let live = self.streams_seconds();
        self.inbox = Some(work_queue::start_for(
            self.instrument().listing(),
            Some(ctx.into()),
            move || {
                if live {
                    service::fetch_klines_live(&symbol, timeframe, CANDLE_LIMIT)
                } else {
                    service::fetch_klines(market.source, &market.ticker, timeframe, CANDLE_LIMIT)
                        .map(Into::into)
                }
            },
        ));
        self.loading = true;
        self.last_fetch = Some(Instant::now());
        self.fetched_for = Some((self.market.clone(), self.timeframe));
    }

    fn streams_seconds(&self) -> bool {
        self.instrument().listing().has_continuous_seconds() && self.timeframe.is_subminute()
    }

    fn instrument(&self) -> InstrumentId {
        InstrumentId::new(self.market.source, &self.market.ticker)
    }

    pub(super) fn stream_seconds(&mut self, ctx: &egui::Context) {
        if cfg!(test) || !self.streams_seconds() {
            return;
        }
        let instrument = self.instrument();
        let symbol = instrument.venue_symbol();
        let Some(plan) = symbol.plan(self.timeframe) else {
            return;
        };
        let base = plan.base();
        let grid = symbol.grid();
        if self.live_feed.is_none() {
            let Some(stream) = service::for_source(instrument.source).candle_stream() else {
                return;
            };
            self.live_feed =
                LiveFeed::connect(stream, instrument.listing(), vec![symbol], base, ctx.into());
        }
        let Some(feed) = &self.live_feed else { return };
        let updates = feed.inbox.drain();
        if updates.is_empty() {
            return;
        }
        let mut candles = std::mem::take(&mut self.candles);
        for (_, candle) in updates {
            if let Some(open_time) =
                self.live_fold
                    .apply(grid, self.timeframe, base, &mut candles, candle)
            {
                self.live_mark = Some(LiveMark::new(open_time, Instant::now()));
            }
        }
        if history::bound(&mut candles, self.range.bars()) {
            self.forget_older();
        }
        self.set_candles(candles);
    }

    pub(super) fn receive_candles(&mut self) {
        let Some(fetch) = &mut self.inbox else {
            return;
        };
        let source = self.market.source;
        let Some(result) = fetch.poll_or(|| Err(ProviderError::interrupted(source))) else {
            return;
        };
        self.inbox = None;
        self.loading = false;
        match result {
            Ok(fresh) => {
                let candles = if self.streams_seconds() {
                    let live = self
                        .last_fetch
                        .zip(self.live_mark)
                        .map(|(at, mark)| mark.for_refresh(at));
                    let grid = source.market_grid(&self.market.ticker);
                    let candles = self.live_fold.merge_fetched(
                        grid,
                        self.timeframe,
                        fresh.candles,
                        fresh.bars,
                        &self.candles,
                        live.unwrap_or_default(),
                        CANDLE_LIMIT as usize,
                    );
                    candles
                } else {
                    fresh.candles
                };
                self.take_newest(candles);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Takes a fetch of the newest candles. A range that keeps history adds it to what is held;
    /// the shortest one is the fetch itself.
    pub(super) fn take_newest(&mut self, fresh: Vec<Kline>) {
        if !self.range.keeps_history() {
            self.set_candles(fresh);
            return;
        }
        let refreshed = history::refreshed(self.market.source, &self.candles, fresh);
        let mut candles = refreshed.candles;
        // New candles add to the range's history, so a run goes on rather than starting over.
        if history::bound(&mut candles, self.range.bars()) || refreshed.restarted {
            self.forget_older();
        }
        self.set_candles(candles);
    }

    pub(super) fn select_market(&mut self, market: PreviewMarket) {
        if market != self.market {
            self.forget_candles();
            self.market = market.clone();
        }
        self.recents.retain(|m| m != &market);
        self.recents.insert(0, market);
        self.recents.truncate(RECENTS_LIMIT);
        self.save(MARKET_KEY, &self.market);
        self.save(RECENTS_KEY, &self.recents);
    }

    pub(in crate::pine_studio) fn select_timeframe(&mut self, timeframe: Timeframe) {
        if timeframe != self.timeframe {
            self.forget_candles();
            self.timeframe = timeframe;
            self.save(TIMEFRAME_KEY, &timeframe);
        }
    }

    /// Drop the old series and the work that could send a late answer for it.
    fn forget_candles(&mut self) {
        self.set_candles(Vec::new());
        self.forget_older();
        self.show_newest_bars();
        self.inbox = None;
        self.live_feed = None;
        self.live_fold.reset();
        self.live_mark = None;
        self.fetched_for = None;
        self.last_fetch = None;
        self.loading = false;
        self.error = None;
    }

    /// Back to the newest bars with the price axis on autoscale, as the workspace does when a
    /// chart's market or timeframe changes. A price range placed by dragging is in the old
    /// market's prices and would leave the new one off screen. The candle count and price zoom
    /// are the person's saved choices, so they stay.
    fn show_newest_bars(&mut self) {
        let (candles, zoom) = (self.card.visible_candles(), self.card.y_zoom());
        self.card.reset_view();
        self.card.set_visible_candles(candles);
        self.card.set_y_zoom(zoom);
    }

    /// The last close and the change across the candles on screen. The warm-up candles off the
    /// left edge are not counted: they would report a move nobody can see.
    pub(super) fn price_line(&self) -> Option<(String, f64)> {
        let last = self.candles.last()?;
        let change = self.card.visible_change(&self.candles)?;
        Some((self.card.price_format().format(last.close), change))
    }
}

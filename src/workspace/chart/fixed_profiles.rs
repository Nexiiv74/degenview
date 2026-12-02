//! Background source candles for the fixed profiles on one chart.

use super::Chart;
use crate::model::Geometry;
use crate::model::forecast::fixed_profile::{History, Window};
use crate::service::notify::Notify;
use crate::service::work_queue::{self, Pending};
use degenview_market::error::{ErrorKind, ProviderError};
use degenview_market::venue::candles::CandleRequest;
use degenview_market_core::exchange::Market;
use degenview_market_core::market::grammar::binance::split_market;
use degenview_market_core::{DataSource, Kline, Timeframe, VenueSymbol};
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIVE_REFRESH: Duration = Duration::from_secs(20);
const RETRY_AFTER: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Profiles {
    timeframe: Option<Timeframe>,
    history: Arc<History>,
    windows: HashMap<Window, Refresh>,
    inbox: Option<(Window, Pending<Answer>)>,
    tick_retry: Option<Instant>,
}

#[derive(Clone, Copy)]
enum Refresh {
    After(Instant),
    Complete,
}

#[derive(Default)]
struct Answer {
    tick: Option<f64>,
    candles: Candles,
    closed: bool,
}

#[derive(Default)]
enum Candles {
    Read(Vec<Kline>),
    Missing,
    #[default]
    Retry,
    NotRequested,
}

impl Chart {
    pub(in crate::workspace) fn prepare_fixed_profiles(
        &mut self,
        ctx: &egui::Context,
        timeframe: Timeframe,
        now_ms: i64,
        hidden: bool,
    ) {
        if hidden
            || self.source != DataSource::Binance
            || self.data_timeframe != Some(timeframe)
            || self.chart.effective_chart_type(self.source).is_synthetic()
        {
            self.chart.set_fixed_profile_history(None);
            return;
        }
        let windows = self
            .drawings
            .iter()
            .filter(|drawing| drawing.is_visible(timeframe))
            .filter_map(|drawing| match drawing.geometry()? {
                Geometry::FixedProfile { a, b } => {
                    Window::for_anchors(&self.candles, a.time_ms, b.time_ms)
                }
                _ => None,
            })
            .collect();
        let history = self
            .fixed_profiles
            .update(windows, timeframe, &self.symbol, now_ms, ctx);
        self.chart.set_fixed_profile_history(history);
        if let Some(wait) = self.fixed_profiles.next_refresh() {
            ctx.request_repaint_after(wait);
        }
    }
}

impl Profiles {
    pub(super) fn clear(&mut self) {
        let revision = self.history.revision.wrapping_add(1);
        *self = Self {
            history: Arc::new(History {
                revision,
                ..History::default()
            }),
            ..Self::default()
        };
    }

    fn changed(&mut self) -> &mut History {
        let history = Arc::make_mut(&mut self.history);
        history.revision = history.revision.wrapping_add(1);
        history
    }

    fn update(
        &mut self,
        wanted: HashSet<Window>,
        timeframe: Timeframe,
        symbol: &str,
        now_ms: i64,
        ctx: &egui::Context,
    ) -> Option<Arc<History>> {
        if self.timeframe != Some(timeframe) {
            // Same symbol, so its price increment remains valid.
            let tick = self.history.tick;
            self.clear();
            Arc::make_mut(&mut self.history).tick = tick;
            self.timeframe = Some(timeframe);
        }
        self.windows.retain(|window, _| wanted.contains(window));
        if self
            .history
            .bars
            .keys()
            .any(|window| !wanted.contains(window))
        {
            self.changed()
                .bars
                .retain(|window, _| wanted.contains(window));
        }
        let now = Instant::now();
        if let Some((window, job)) = &mut self.inbox
            && let Some(answer) = job.poll_or(Answer::default)
        {
            let window = *window;
            self.inbox = None;
            if let Some(tick) = answer.tick {
                self.changed().tick = Some(tick);
            }
            if wanted.contains(&window) {
                let refresh = match answer.candles {
                    Candles::Read(bars) => {
                        if self
                            .history
                            .bars
                            .get(&window)
                            .is_none_or(|old| **old != bars)
                        {
                            self.changed().bars.insert(window, Arc::new(bars));
                        }
                        Some(if answer.closed {
                            Refresh::Complete
                        } else {
                            Refresh::After(now + LIVE_REFRESH)
                        })
                    }
                    Candles::Missing => {
                        if self.history.bars.contains_key(&window) {
                            self.changed().bars.remove(&window);
                        }
                        Some(Refresh::Complete)
                    }
                    Candles::Retry => Some(Refresh::After(now + RETRY_AFTER)),
                    Candles::NotRequested => None,
                };
                if let Some(refresh) = refresh {
                    self.windows.insert(window, refresh);
                }
            }
        }
        if self.inbox.is_none() && !wanted.is_empty() {
            let perpetual = split_market(symbol).1 == Market::Perpetual;
            let fetch_tick =
                self.history.tick.is_none() && self.tick_retry.is_none_or(|time| time <= now);
            let range = wanted
                .iter()
                .filter_map(|window| {
                    let finer = window.finer(timeframe, perpetual)?;
                    match self.windows.get(window) {
                        None => Some((*window, finer, false)),
                        Some(Refresh::After(at)) if *at <= now => Some((*window, finer, true)),
                        _ => None,
                    }
                })
                .min_by_key(|(window, _, refresh)| (*refresh, window.start));
            let job = match range {
                Some((window, finer, _)) => Some((window, Some(finer))),
                None if fetch_tick => wanted.iter().next().map(|window| (*window, None)),
                None => None,
            };
            if let Some((window, finer)) = job {
                if fetch_tick {
                    self.tick_retry = Some(now + RETRY_AFTER);
                }
                let symbol = VenueSymbol::new(DataSource::Binance, symbol);
                let held = self.history.bars.get(&window).cloned();
                let wake = ctx.clone();
                let notify = Some(Notify::new(move || wake.request_repaint()));
                let job = work_queue::start_for(symbol.listing(), notify, move || {
                    let tick = fetch_tick
                        .then(|| crate::service::binance_price_tick(&symbol).ok().flatten())
                        .flatten();
                    let candles = finer.map_or(Candles::NotRequested, |interval| {
                        load(
                            &symbol,
                            window,
                            interval,
                            now_ms,
                            held.as_deref().map(Vec::as_slice),
                            crate::service::fetch_candles,
                        )
                    });
                    Answer {
                        tick,
                        candles,
                        closed: now_ms >= window.end,
                    }
                });
                self.inbox = Some((window, job));
            }
        }
        (!wanted.is_empty()).then(|| Arc::clone(&self.history))
    }

    fn next_refresh(&self) -> Option<Duration> {
        if self.inbox.is_some() {
            return None;
        }
        self.windows
            .values()
            .filter_map(|refresh| match refresh {
                Refresh::After(at) => Some(at.saturating_duration_since(Instant::now())),
                Refresh::Complete => None,
            })
            .filter(|wait| !wait.is_zero())
            .min()
    }
}

fn load(
    symbol: &VenueSymbol,
    window: Window,
    interval: Timeframe,
    now_ms: i64,
    held: Option<&[Kline]>,
    fetch: impl FnOnce(&CandleRequest<'_>) -> Result<Vec<Kline>, ProviderError>,
) -> Candles {
    let end = window.end.min(now_ms.saturating_add(1));
    let start = held
        .and_then(|bars| bars.last())
        .map_or(window.start, |last| last.open_time);
    if start >= end {
        return Candles::Retry;
    }
    let max = (end - start + interval.nominal_ms() - 1) / interval.nominal_ms();
    let candles = match fetch(&CandleRequest::between(
        symbol,
        interval,
        start,
        end,
        max as usize,
    )) {
        Ok(candles) => candles,
        Err(error)
            if matches!(
                error.kind,
                ErrorKind::UnknownSymbol | ErrorKind::Unsupported { .. }
            ) =>
        {
            return Candles::Missing;
        }
        Err(error)
            if matches!(error.kind, ErrorKind::NoData | ErrorKind::NoOlderData)
                && now_ms >= window.end =>
        {
            return Candles::Missing;
        }
        Err(_) => return Candles::Retry,
    };
    let mut bars: Vec<_> = held
        .into_iter()
        .flatten()
        .take_while(|bar| bar.open_time < start)
        .cloned()
        .collect();
    bars.extend(candles);
    if window.covers(&bars, interval, now_ms) {
        Candles::Read(bars)
    } else if now_ms >= window.end {
        Candles::Missing
    } else {
        Candles::Retry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use degenview_market::venue::candles::Span;

    fn candle(at: i64, volume: f64) -> Kline {
        Kline {
            open_time: at,
            close_time: at + 59_999,
            open: 100.0,
            high: 100.0,
            low: 100.0,
            close: 100.0,
            volume,
        }
    }

    #[test]
    fn a_live_profile_refreshes_its_last_source_bar_and_keeps_the_prefix() {
        let symbol = VenueSymbol::new(DataSource::Binance, "BTCUSDT");
        let window = Window {
            start: 0,
            end: 180_000,
        };
        let held = [candle(0, 1.0), candle(60_000, 2.0)];
        let reply = load(
            &symbol,
            window,
            Timeframe::MINUTE_1,
            180_000,
            Some(&held),
            |request| {
                assert_eq!(request.symbol.as_str(), "BTCUSDT");
                assert_eq!(request.timeframe, Timeframe::MINUTE_1);
                assert_eq!(
                    request.span,
                    Span::Between {
                        start_ms: 60_000,
                        end_ms: 180_000,
                        max: 2
                    }
                );
                Ok(vec![candle(60_000, 3.0), candle(120_000, 4.0)])
            },
        );
        let Candles::Read(bars) = reply else {
            panic!("complete source span")
        };
        assert_eq!(
            bars,
            [candle(0, 1.0), candle(60_000, 3.0), candle(120_000, 4.0)]
        );
    }

    #[test]
    fn gaps_in_historical_fine_candles_keep_the_chart_candle_fallback() {
        let symbol = VenueSymbol::new(DataSource::Binance, "BTCUSDT");
        let window = Window {
            start: 0,
            end: 180_000,
        };
        assert!(matches!(
            load(&symbol, window, Timeframe::MINUTE_1, 180_000, None, |_| {
                Ok(vec![candle(0, 1.0), candle(120_000, 1.0)])
            }),
            Candles::Missing
        ));
    }
}

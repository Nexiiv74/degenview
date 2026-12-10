//! Live candles from a socket and how they meet the REST snapshots that refresh a chart.
//!
//! The rules are pure so the chart and every compared market fold alike: the workspace owns the
//! feed and the clock.

use super::bucket::Grid;
use crate::{Kline, Timeframe};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Folds a live kline into `candles`: it replaces the newest candle of its open time or follows
/// it. A kline older than the newest candle (a late final tick of the bar before one REST already
/// brought) is ignored, so the series stays ascending. Returns whether the candles changed.
pub fn apply_live(candles: &mut Vec<Kline>, kline: Kline) -> bool {
    match candles.last_mut() {
        Some(last) if last.open_time == kline.open_time => {
            let changed = *last != kline;
            *last = kline;
            changed
        }
        Some(last) if last.open_time > kline.open_time => false,
        _ => {
            candles.push(kline);
            true
        }
    }
}

/// Folds what a price socket saw of a bar into `candles`, the series of `target` cut on `grid`.
/// Such a socket sends prices, not candles: `seen` holds only the ones that arrived since it
/// connected. It extends the newest candle, whose open and volume stay as REST gave them, so the
/// next refresh replaces it freely. It never starts a candle: that would close the one before
/// with figures the socket does not have (alerts act on a closed bar), so a new bar waits for
/// the refresh that brings both. Returns the open time of the candle that changed, or `None`
/// when nothing did.
pub fn extend_live(
    grid: Grid,
    target: Timeframe,
    candles: &mut Vec<Kline>,
    seen: &Kline,
) -> Option<i64> {
    let open_time = grid.bucket_start_ms(target, seen.open_time);
    let last = candles.last()?;
    if last.open_time != open_time {
        return None;
    }
    let candle = Kline {
        high: last.high.max(seen.high),
        low: last.low.min(seen.low),
        close: seen.close,
        ..last.clone()
    };
    apply_live(candles, candle).then_some(open_time)
}

/// Folds the live klines of a source's own (base) candle length into the series of a coarser
/// timeframe, the way the source's candles of that length fold, on the source's grid: a `22m`
/// chart takes the one-minute stream, a currency pair's daily candle rolls over at 17:00 New York.
///
/// A kline is a running total of its bar, sent over and over until the bar closes, so the forming
/// bucket is rebuilt from the latest state of each base bar it holds, never added to. What the
/// socket did not see of the bucket (the bars before it connected) is what the series held of it
/// when its first kline arrived, so the bucket keeps its open, its range and its volume. The one
/// bar that was open then is already in that figure, so only what it traded since counts. When the
/// REST answer brings the bucket's own base bars ([`LiveFold::merge_fetched`]), the bucket is those
/// bars instead, and the held candle is not needed.
#[derive(Debug, Default)]
pub struct LiveFold {
    forming: Option<Forming>,
}

/// The bucket being built.
#[derive(Debug)]
struct Forming {
    grid: Grid,
    target: Timeframe,
    open_time: i64,
    /// The candle the series held for this bucket before the first live kline of it.
    held: Option<Kline>,
    /// The volume of that first kline, already in `held`.
    first_volume: f64,
    /// The latest state of each live base bar of the bucket.
    bars: BTreeMap<i64, Kline>,
}

impl Forming {
    fn begin(
        grid: Grid,
        target: Timeframe,
        open_time: i64,
        held: Option<&Kline>,
        first: &Kline,
    ) -> Self {
        Self {
            grid,
            target,
            open_time,
            held: held.filter(|held| held.open_time == open_time).cloned(),
            first_volume: first.volume,
            bars: BTreeMap::new(),
        }
    }

    /// A bucket made of base bars alone, the way REST brought them.
    fn from_bars(grid: Grid, target: Timeframe, open_time: i64, bars: Vec<Kline>) -> Self {
        let mut forming = Self {
            grid,
            target,
            open_time,
            held: None,
            first_volume: 0.0,
            bars: BTreeMap::new(),
        };
        for bar in bars {
            forming.take(bar);
        }
        forming
    }

    fn is_of(&self, grid: Grid, target: Timeframe, open_time: i64) -> bool {
        self.grid == grid && self.target == target && self.open_time == open_time
    }

    /// Takes in the state of a base bar, from the socket or from REST. A bar's volume is a running
    /// total that only grows, so the state with more of it is the later one and replaces what is
    /// stored; one with less is an older account and is dropped. On a tie the arriving state wins.
    fn take(&mut self, bar: Kline) {
        match self.bars.get(&bar.open_time) {
            Some(stored) if bar.volume < stored.volume => {}
            _ => {
                self.bars.insert(bar.open_time, bar);
            }
        }
    }

    /// The bucket as a candle: its bars folded, joined with what was held before them.
    fn candle(&self) -> Option<Kline> {
        let mut bars = self.bars.values();
        let first = bars.next()?;
        let mut candle = Kline {
            open_time: self.open_time,
            close_time: self.grid.next_bucket_start_ms(self.target, self.open_time) - 1,
            ..first.clone()
        };
        for bar in bars {
            candle.absorb(bar);
        }
        if let Some(held) = &self.held {
            candle.open = held.open;
            candle.high = candle.high.max(held.high);
            candle.low = candle.low.min(held.low);
            candle.volume += held.volume - self.first_volume;
        }
        Some(candle)
    }
}

impl LiveFold {
    /// Forgets the bucket in progress: the series now holds a fresher account of it than the
    /// socket's bars (a refresh replaced it), or is another market's or timeframe's.
    pub fn reset(&mut self) {
        self.forming = None;
    }

    /// Merges a REST answer into `current`, the candles held, as [`merge_fetched`] does, and
    /// tells the fold what the answer is. `bars` are the base candles of the answer's newest
    /// bucket of `target` on `grid`, fetched on their own (empty when the source has the target itself or
    /// the request failed).
    ///
    /// A snapshot that reaches the forming bucket can replace it when the socket was quiet during
    /// the request. With `bars`, the forming bucket is those bars merged with the
    /// socket's, bar by bar (the state with more volume wins), so what the socket missed before
    /// it connected, or while it was quiet, is not lost and nothing is counted twice; a bucket
    /// the socket has not reached yet starts from them, and one newer than them is left alone.
    /// The merged series then takes the forming candle in place of its newest candle, never an
    /// older one: REST's finished copy of an earlier bucket stays. With no `bars` the held-candle
    /// rule of [`apply`](Self::apply) stands in.
    #[allow(clippy::too_many_arguments)]
    pub fn merge_fetched(
        &mut self,
        grid: Grid,
        target: Timeframe,
        fetched: Vec<Kline>,
        bars: Vec<Kline>,
        current: &[Kline],
        live: LiveRefresh,
        limit: usize,
    ) -> Vec<Kline> {
        let bucket = bars
            .last()
            .map(|bar| grid.bucket_start_ms(target, bar.open_time));
        let snapshot_end = bucket.max(fetched.last().map(|candle| candle.open_time));
        if !matches!(live, LiveRefresh::Updated(_))
            && self
                .forming
                .as_ref()
                .is_some_and(|forming| snapshot_end >= Some(forming.open_time))
        {
            self.reset();
        }
        if let Some(bucket) = bucket {
            match &mut self.forming {
                Some(forming) if forming.is_of(grid, target, bucket) => {
                    for bar in bars {
                        forming.take(bar);
                    }
                    forming.held = None;
                }
                Some(forming) if forming.target == target && forming.open_time > bucket => {}
                _ => self.forming = Some(Forming::from_bars(grid, target, bucket, bars)),
            }
        }
        let mut merged = merge_fetched(fetched, current, live, limit);
        if let Some(bucket) = bucket
            && let Some(forming) = self
                .forming
                .as_ref()
                .filter(|f| f.is_of(grid, target, bucket))
            && merged.last().is_none_or(|last| last.open_time <= bucket)
            && let Some(candle) = forming.candle()
        {
            apply_live(&mut merged, candle);
        }
        merged
    }

    /// Folds `kline`, a live kline of `base` candles, into `candles`, the series of `target` cut
    /// on `grid`:
    /// the forming bucket's candle replaces the newest candle of its open time or follows it. A
    /// kline of a bucket older than the newest candle is ignored, so the series stays ascending.
    /// Returns the open time of the bucket that changed, or `None` when nothing did.
    ///
    /// When `base` is the target, the kline is the candle itself and replaces it as it is.
    pub fn apply(
        &mut self,
        grid: Grid,
        target: Timeframe,
        base: Timeframe,
        candles: &mut Vec<Kline>,
        kline: Kline,
    ) -> Option<i64> {
        if base == target {
            self.forming = None;
            let open_time = kline.open_time;
            return apply_live(candles, kline).then_some(open_time);
        }
        let open_time = grid.bucket_start_ms(target, kline.open_time);
        if candles
            .last()
            .is_some_and(|last| last.open_time > open_time)
        {
            return None;
        }
        let mut forming = match self.forming.take() {
            Some(forming) if forming.is_of(grid, target, open_time) => forming,
            _ => Forming::begin(grid, target, open_time, candles.last(), &kline),
        };
        forming.take(kline);
        let candle = forming.candle();
        self.forming = Some(forming);
        apply_live(candles, candle?).then_some(open_time)
    }
}

/// The newest bar a socket delivered, and when: what a REST refresh must not overwrite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveMark {
    open_time: i64,
    arrived: Instant,
}

impl LiveMark {
    pub fn new(open_time: i64, arrived: Instant) -> Self {
        Self { open_time, arrived }
    }

    /// How long ago the socket delivered it.
    pub fn age(&self) -> Duration {
        self.arrived.elapsed()
    }

    pub fn for_refresh(&self, request_started: Instant) -> LiveRefresh {
        if self.arrived >= request_started {
            LiveRefresh::Updated(self.open_time)
        } else {
            LiveRefresh::Quiet
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiveRefresh {
    /// The chart has received no live candles for this market and timeframe.
    #[default]
    Unseen,
    /// The feed last updated before the request, so the snapshot can refresh any candle it covers.
    Quiet,
    /// The feed updated during the request, with this as its newest candle's open time.
    Updated(i64),
}

/// After the first live update, merge by open time from the start of the snapshot. Keep held
/// candles the snapshot missed. When both hold a candle, use the snapshot's copy, except for a
/// live candle updated during the request when the snapshot has not advanced past it. Keeps the
/// newest `limit` candles.
fn merge_fetched(
    mut fetched: Vec<Kline>,
    current: &[Kline],
    live: LiveRefresh,
    limit: usize,
) -> Vec<Kline> {
    if live != LiveRefresh::Unseen {
        let start = fetched.first().map_or(i64::MIN, |candle| candle.open_time);
        let live_from = match live {
            LiveRefresh::Updated(open) => Some(
                fetched
                    .last()
                    .map_or(open, |candle| open.max(candle.open_time)),
            ),
            LiveRefresh::Quiet | LiveRefresh::Unseen => None,
        };
        let first_held = current.partition_point(|candle| candle.open_time < start);
        let mut held = current[first_held..].iter().peekable();
        let mut merged = Vec::with_capacity(fetched.len().max(held.len()));
        for candle in fetched {
            while let Some(earlier) = held.next_if(|bar| bar.open_time < candle.open_time) {
                merged.push(earlier.clone());
            }
            let same = held.next_if(|bar| bar.open_time == candle.open_time);
            if let Some(live) = same.filter(|bar| live_from == Some(bar.open_time)) {
                merged.push(live.clone());
            } else {
                merged.push(candle);
            }
        }
        merged.extend(held.cloned());
        fetched = merged;
    }
    if fetched.len() > limit {
        fetched.drain(..fetched.len() - limit);
    }
    fetched
}

#[cfg(test)]
mod tests;

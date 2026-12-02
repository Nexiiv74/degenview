//! Which Binance candles a fixed range profile uses, independent of the plot's price scale.

use degenview_market_core::{Kline, Timeframe};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_SOURCE_BARS: i64 = 5_000;
const MINUTE: i64 = 60_000;
const INTERVALS: [Timeframe; 7] = [
    Timeframe::MINUTE_1,
    Timeframe::MINUTE_5,
    Timeframe::MINUTE_15,
    Timeframe::MINUTE_30,
    Timeframe::HOUR_1,
    Timeframe::HOUR_4,
    Timeframe::DAY_1,
];

/// Inclusive left candle, exclusive end of the right candle.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Window {
    pub start: i64,
    pub end: i64,
}

impl Window {
    pub fn from_bars(first: &Kline, last: &Kline) -> Self {
        Self {
            start: first.open_time,
            end: last.close_time.saturating_add(1),
        }
    }

    /// Resolve the anchors to their nearest loaded candle opens. Between two opens, a tie
    /// selects the later one, as when rounding the plotted fractional bar index.
    pub fn for_anchors(bars: &[Kline], a: i64, b: i64) -> Option<Self> {
        if a.min(b) > bars.last()?.close_time {
            return None;
        }
        let nearest = |time| {
            let next = bars.partition_point(|bar| bar.open_time <= time);
            match (
                next.checked_sub(1).and_then(|i| bars.get(i)),
                bars.get(next),
            ) {
                (Some(left), Some(right))
                    if left.open_time.abs_diff(time) < right.open_time.abs_diff(time) =>
                {
                    left
                }
                (_, Some(right)) => right,
                (Some(left), None) => left,
                (None, None) => &bars[0],
            }
        };
        Some(Self::from_bars(nearest(a.min(b)), nearest(a.max(b))))
    }

    pub fn count(self, timeframe: Timeframe) -> i64 {
        (self.end - self.start).div_euclid(timeframe.nominal_ms())
    }

    /// Use the first documented interval with fewer than 5,000 candles on spot, and the next
    /// finer interval on perpetuals. Both must split the range without crossing an anchor.
    pub fn finer(self, chart: Timeframe, perpetual: bool) -> Option<Timeframe> {
        let chart_ms = chart.nominal_ms();
        let fits = |interval: &Timeframe| {
            let step = interval.nominal_ms();
            step < chart_ms
                && self.start.rem_euclid(step) == 0
                && self.end.rem_euclid(step) == 0
                && (1..MAX_SOURCE_BARS).contains(&self.count(*interval))
        };
        if chart.is_subminute() || self.end - self.start <= 5 * MINUTE {
            return Some(Timeframe::SECOND_1).filter(fits);
        }
        if perpetual {
            return INTERVALS
                .into_iter()
                .rev()
                .find(|tf| tf.nominal_ms() < chart_ms)
                .filter(fits);
        }
        INTERVALS.into_iter().find(fits)
    }

    /// An incomplete or misaligned series cannot stand in for the selected chart candles.
    /// The latest source candle may still be forming.
    pub fn covers(self, bars: &[Kline], interval: Timeframe, now_ms: i64) -> bool {
        let step = interval.nominal_ms();
        let elapsed = (now_ms.min(self.end) - self.start).max(0);
        let closed = elapsed / step;
        !bars.is_empty()
            && bars.len() as i64 >= closed
            && bars.iter().enumerate().all(|(index, bar)| {
                bar.open_time == self.start + index as i64 * step && bar.open_time < self.end
            })
    }
}

/// A read-only view of the profile inputs for a chart. The revision invalidates projected shapes
/// when a request finishes even if the chart candles themselves are the same.
#[derive(Clone, Default)]
pub(crate) struct History {
    pub revision: u64,
    pub tick: Option<f64>,
    pub bars: HashMap<Window, Arc<Vec<Kline>>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(at: i64, step: i64) -> Kline {
        Kline {
            open_time: at,
            close_time: at + step - 1,
            open: 100.0,
            high: 100.0,
            low: 100.0,
            close: 100.0,
            volume: 1.0,
        }
    }

    #[test]
    fn selects_binance_intervals_for_the_entire_inclusive_range() {
        let span = |minutes| Window {
            start: 0,
            end: MINUTE * minutes,
        };
        for (window, chart, futures, expected) in [
            (
                span(60),
                Timeframe::HOUR_1,
                false,
                Some(Timeframe::MINUTE_1),
            ),
            (
                span(60 * 83),
                Timeframe::HOUR_1,
                false,
                Some(Timeframe::MINUTE_1),
            ),
            (
                span(60 * 84),
                Timeframe::HOUR_1,
                false,
                Some(Timeframe::MINUTE_5),
            ),
            (
                span(60 * 300),
                Timeframe::HOUR_1,
                true,
                Some(Timeframe::MINUTE_30),
            ),
            (
                span(5),
                Timeframe::MINUTE_5,
                false,
                Some(Timeframe::SECOND_1),
            ),
            (span(5), Timeframe::SECOND_1, false, None),
        ] {
            assert_eq!(window.finer(chart, futures), expected);
        }
    }

    #[test]
    fn resolves_reversed_anchors_and_requires_the_closed_source_candles() {
        let hour = 60 * MINUTE;
        let bars = [bar(0, hour), bar(hour, hour)];
        let window = Window::for_anchors(&bars, hour, hour / 4).unwrap();
        assert_eq!(
            window,
            Window {
                start: 0,
                end: 2 * hour
            }
        );
        let minute = Timeframe::MINUTE_1;
        let mut fine: Vec<_> = (0..120).map(|i| bar(i * MINUTE, MINUTE)).collect();
        assert!(window.covers(&fine, minute, 2 * hour));
        fine.remove(20);
        assert!(!window.covers(&fine, minute, 2 * hour));
        assert!(!window.covers(&fine, minute, 60 * MINUTE));
        assert!(window.covers(&fine[..20], minute, 20 * MINUTE + 200));
    }
}

//! The available timeframes and keyboard order of the picker.

use crate::i18n::tr;
use degenview_market_core::{Section, TimeUnit, Timeframe};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Step {
    Previous,
    Next,
}

pub(super) struct Catalog {
    sections: Vec<(Section, Vec<Timeframe>)>,
}

impl Catalog {
    pub(super) fn new(favorites: &[Timeframe], custom: &[Timeframe]) -> Self {
        const EXTRA: &[(TimeUnit, &[u16])] = &[
            (TimeUnit::Second, &[5, 10]),
            (
                TimeUnit::Minute,
                &[2, 3, 4, 6, 7, 8, 10, 12, 20, 24, 45, 90],
            ),
            (TimeUnit::Hour, &[2, 3, 6, 7, 18]),
            (TimeUnit::Day, &[2, 3]),
            (TimeUnit::Month, &[3]),
        ];
        let mut timeframes = Timeframe::PRESETS.to_vec();
        timeframes.extend(favorites);
        timeframes.extend(custom);
        for &(unit, counts) in EXTRA {
            timeframes.extend(
                counts
                    .iter()
                    .map(|&count| Timeframe::new(count, unit).expect("valid preset")),
            );
        }
        timeframes.sort_unstable();
        timeframes.dedup();
        let sections = [
            Section::Seconds,
            Section::Minutes,
            Section::Hours,
            Section::DaysAndUp,
        ]
        .into_iter()
        .map(|section| {
            let rows = timeframes
                .iter()
                .copied()
                .filter(|timeframe| timeframe.section() == section)
                .collect();
            (section, rows)
        })
        .collect();
        Self { sections }
    }

    pub(super) fn sections(&self) -> &[(Section, Vec<Timeframe>)] {
        &self.sections
    }

    pub(super) fn all(&self) -> impl Iterator<Item = Timeframe> + '_ {
        self.sections
            .iter()
            .flat_map(|(_, rows)| rows.iter().copied())
    }

    pub(super) fn contains(&self, timeframe: Timeframe) -> bool {
        self.all().any(|shown| shown == timeframe)
    }

    pub(super) fn step(&self, from: Timeframe, step: Step) -> Option<Timeframe> {
        let index = self.all().position(|timeframe| timeframe == from);
        let next = match step {
            Step::Previous => index?.checked_sub(1)?,
            Step::Next => index.map_or(0, |index| index + 1),
        };
        self.all().nth(next)
    }
}

pub(super) fn title(section: Section) -> &'static str {
    match section {
        Section::Seconds => tr!("Seconds"),
        Section::Minutes => tr!("Minutes"),
        Section::Hours => tr!("Hours"),
        Section::DaysAndUp => tr!("Days and up"),
    }
}

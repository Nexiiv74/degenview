//! Chart toolbar favorites and the custom timeframes available in the picker.
//! The shared setting keeps both lists together so adding and starring an interval is one write.

use super::Store;
use degenview_market_core::Timeframe;
use serde::{Deserialize, Serialize};

pub const KEY: &str = "timeframePicker.favorites";
pub(crate) const LEGACY_KEY: &str = "timeframePicker.pinned";

pub const DEFAULT: [Timeframe; 9] = [
    Timeframe::MINUTE_1,
    Timeframe::MINUTE_3,
    Timeframe::MINUTE_5,
    Timeframe::MINUTE_15,
    Timeframe::MINUTE_30,
    Timeframe::MINUTE_45,
    Timeframe::HOUR_1,
    Timeframe::HOUR_4,
    Timeframe::DAY_1,
];

pub struct TimeframePreferences {
    pub favorites: Vec<Timeframe>,
    pub custom: Vec<Timeframe>,
}

#[derive(Deserialize, Serialize)]
struct Saved {
    favorites: Vec<String>,
    custom: Vec<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Nex(Saved),
    Official(Vec<String>),
}

impl Saved {
    fn from_pins(custom: Vec<String>) -> Self {
        let favorites = DEFAULT
            .into_iter()
            .map(Timeframe::label)
            .chain(custom.iter().cloned())
            .collect();
        Self { favorites, custom }
    }

    fn preferences(self) -> TimeframePreferences {
        TimeframePreferences {
            favorites: timeframes(&self.favorites),
            custom: timeframes(&self.custom),
        }
    }
}

fn timeframes(labels: &[String]) -> Vec<Timeframe> {
    let mut list: Vec<_> = labels
        .iter()
        .filter_map(|label| Timeframe::parse(label).ok())
        .collect();
    list.sort_unstable();
    list.dedup();
    list
}

fn set_member(labels: &mut Vec<String>, timeframe: Timeframe, present: bool) -> bool {
    let previous_len = labels.len();
    let matches = |label: &String| Timeframe::parse(label) == Ok(timeframe);
    if !present {
        labels.retain(|label| !matches(label));
    } else if !labels.iter().any(matches) {
        labels.push(timeframe.label());
    }
    labels.len() != previous_len
}

impl Store {
    /// Reads the sorted row and custom catalog. Old pins seed both lists until the first edit.
    pub fn timeframe_preferences(&self) -> TimeframePreferences {
        self.saved_timeframes()
            .unwrap_or_else(|_| Saved::from_pins(Vec::new()))
            .preferences()
    }

    pub fn set_timeframe_favorite(
        &self,
        timeframe: Timeframe,
        favorite: bool,
    ) -> rusqlite::Result<()> {
        self.edit_timeframes(|saved| set_member(&mut saved.favorites, timeframe, favorite))
    }

    pub fn add_custom_timeframe(
        &self,
        timeframe: Timeframe,
        favorite: bool,
    ) -> rusqlite::Result<()> {
        self.edit_timeframes(|saved| {
            let added = set_member(&mut saved.custom, timeframe, true);
            let starred = favorite && set_member(&mut saved.favorites, timeframe, true);
            added || starred
        })
    }

    fn saved_timeframes(&self) -> rusqlite::Result<Saved> {
        match self.setting_strict(KEY)? {
            Some(Stored::Nex(saved)) => Ok(saved),
            Some(Stored::Official(favorites)) => Ok(Saved {
                favorites,
                custom: self.setting_strict(LEGACY_KEY)?.unwrap_or_default(),
            }),
            None => Ok(Saved::from_pins(
                self.setting_strict(LEGACY_KEY)?.unwrap_or_default(),
            )),
        }
    }

    fn edit_timeframes(&self, update: impl FnOnce(&mut Saved) -> bool) -> rusqlite::Result<()> {
        self.in_transaction(|| {
            let mut saved = self.saved_timeframes()?;
            if update(&mut saved) {
                self.set_setting(KEY, &saved)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> Timeframe {
        Timeframe::parse("22m").unwrap()
    }

    #[test]
    fn the_default_row_is_sorted_and_a_saved_empty_row_stays_empty() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.timeframe_preferences().favorites, DEFAULT);
        for timeframe in DEFAULT {
            store.set_timeframe_favorite(timeframe, false).unwrap();
        }
        assert!(store.timeframe_preferences().favorites.is_empty());
    }

    #[test]
    fn an_old_pin_comes_over_once_and_stays_in_the_catalog_after_unstarring() {
        let store = Store::open_in_memory().unwrap();
        store
            .set_setting(LEGACY_KEY, &["22m", "1h", "22m"])
            .unwrap();
        let mut expected = DEFAULT.to_vec();
        expected.insert(4, custom());
        assert_eq!(store.timeframe_preferences().favorites, expected);
        store.set_timeframe_favorite(custom(), false).unwrap();
        store.set_setting(LEGACY_KEY, &["10s"]).unwrap();
        let settings = store.timeframe_preferences();
        assert_eq!(settings.favorites, DEFAULT);
        assert!(settings.custom.contains(&custom()));
        assert!(!settings.custom.contains(&Timeframe::SECOND_10));
    }

    #[test]
    fn adding_a_custom_timeframe_and_starring_it_are_independent() {
        let store = Store::open_in_memory().unwrap();
        let before = store.timeframe_preferences_cached();
        assert!(std::sync::Arc::ptr_eq(
            &before,
            &store.timeframe_preferences_cached()
        ));
        store.add_custom_timeframe(custom(), false).unwrap();
        let added = store.timeframe_preferences_cached();
        assert_eq!(added.custom, [custom()]);
        assert_eq!(added.favorites, DEFAULT);
        store.set_timeframe_favorite(custom(), true).unwrap();
        store.set_timeframe_favorite(custom(), true).unwrap();
        assert_eq!(store.timeframe_preferences_cached().favorites[4], custom());
        store.set_timeframe_favorite(custom(), false).unwrap();
        assert_eq!(store.timeframe_preferences_cached().custom, [custom()]);
    }

    #[test]
    fn a_future_label_survives_an_edit_and_equivalent_labels_have_one_star() {
        let store = Store::open_in_memory().unwrap();
        let saved = Saved {
            favorites: ["60m", "1h", "future interval"].map(str::to_owned).to_vec(),
            custom: Vec::new(),
        };
        store.set_setting(KEY, &saved).unwrap();
        assert_eq!(store.timeframe_preferences().favorites, [Timeframe::HOUR_1]);
        store
            .set_timeframe_favorite(Timeframe::HOUR_1, false)
            .unwrap();
        assert_eq!(
            store.setting::<Saved>(KEY).unwrap().favorites,
            ["future interval"]
        );
    }
}

#[cfg(test)]
#[test]
fn reads_the_official_release_favorites_and_pins_together() {
    let store = Store::open_in_memory().unwrap();
    store.set_setting(KEY, &["5s", "4h"]).unwrap();
    store.set_setting(LEGACY_KEY, &["22m"]).unwrap();
    let saved = store.timeframe_preferences();
    assert_eq!(saved.favorites, [Timeframe::SECOND_5, Timeframe::HOUR_4]);
    assert_eq!(saved.custom, [Timeframe::parse("22m").unwrap()]);
    store
        .set_timeframe_favorite(Timeframe::SECOND_5, false)
        .unwrap();
    assert_eq!(store.timeframe_preferences().favorites, [Timeframe::HOUR_4]);
}

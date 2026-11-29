use super::catalog::{Catalog, Step, title};
use super::state::{State, Typed};
use super::*;
use crate::model::{Section, TimeUnit, TimeframeParseError};
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2};
use std::collections::HashMap;

fn custom(count: u16, unit: TimeUnit) -> Timeframe {
    Timeframe::new(count, unit).expect("in range")
}

#[test]
fn the_catalog_keeps_its_groups_with_long_custom_minutes() {
    let long_minute = custom(125, TimeUnit::Minute);
    let added = custom(22, TimeUnit::Minute);
    let catalog = Catalog::new(&[Timeframe::HOUR_1, added], &[long_minute, added]);
    let sections = catalog.sections();
    assert_eq!(
        sections
            .iter()
            .map(|(section, _)| *section)
            .collect::<Vec<_>>(),
        [
            Section::Seconds,
            Section::Minutes,
            Section::Hours,
            Section::DaysAndUp
        ]
    );
    assert_eq!(
        sections[0].1,
        [
            Timeframe::SECOND_1,
            Timeframe::SECOND_5,
            Timeframe::SECOND_10,
            Timeframe::SECOND_15,
            Timeframe::SECOND_30,
            Timeframe::SECOND_45,
        ]
    );
    assert_eq!(title(Section::DaysAndUp), "Days and up");
    let minutes = &sections[1].1;
    assert_eq!(minutes.last(), Some(&long_minute));
    assert_eq!(
        minutes
            .iter()
            .filter(|&&timeframe| timeframe == added)
            .count(),
        1
    );
    assert!(minutes.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(
        catalog.step(long_minute, Step::Next),
        Some(Timeframe::HOUR_1)
    );
    assert_eq!(
        catalog.step(Timeframe::HOUR_1, Step::Previous),
        Some(long_minute)
    );
    assert_eq!(
        catalog.step(custom(42, TimeUnit::Second), Step::Next),
        Some(Timeframe::SECOND_1)
    );
}

#[test]
fn the_field_is_read_as_a_timeframe() {
    assert_eq!(Typed::read(""), Typed::Empty);
    assert_eq!(Typed::read("   "), Typed::Empty);
    assert_eq!(
        Typed::read("22m"),
        Typed::Valid(custom(22, TimeUnit::Minute))
    );
    assert_eq!(Typed::read("60"), Typed::Valid(Timeframe::HOUR_1));
    assert_eq!(
        Typed::read("30s"),
        Typed::Valid(custom(30, TimeUnit::Second))
    );
    assert_eq!(
        Typed::read("60s"),
        Typed::Invalid(TimeframeParseError::OutOfRange {
            unit: TimeUnit::Second,
            max: 59
        })
    );
    assert!(matches!(Typed::read("soon"), Typed::Invalid(_)));
}

#[test]
fn the_highlight_follows_the_arrows_then_the_text_then_the_current_timeframe() {
    let current = Timeframe::HOUR_1;
    let mut state = State::default();
    assert_eq!(state.highlighted(current), Some(current));
    state.query = "22m".to_owned();
    assert_eq!(
        state.highlighted(current),
        Some(custom(22, TimeUnit::Minute))
    );
    state.moved = Some(Timeframe::DAY_1);
    assert_eq!(state.highlighted(current), Some(Timeframe::DAY_1));
    state.moved = None;
    state.query = "60s".to_owned();
    assert_eq!(state.highlighted(current), None);
}

/// A button with the picker open under it, driven by raw events. What a screen reader would call
/// each widget tells where it is.
struct Harness {
    ctx: egui::Context,
    time: f64,
    button: Rect,
    labels: HashMap<String, Rect>,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut harness = Self {
            ctx,
            time: 0.0,
            button: Rect::NOTHING,
            labels: HashMap::new(),
        };
        harness.frame(Vec::new(), &Self::input(&[], &[]));
        harness
    }

    fn input<'a>(
        favorites: &'a [Timeframe],
        sources: &'a [DataSource],
    ) -> TimeframePickerInput<'a> {
        TimeframePickerInput {
            current: Timeframe::HOUR_1,
            favorites,
            custom: &[],
            sources,
        }
    }

    fn frame(&mut self, events: Vec<Event>, input: &TimeframePickerInput) -> Option<TimeframePick> {
        self.time += 0.1;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                egui::vec2(900.0, 700.0),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut picked = None;
        let mut button = self.button;
        let mut output = self.ctx.run_ui(raw, |ui| {
            let response = ui.button("Timeframe");
            button = response.rect;
            picked = show(ui, &response, input);
        });
        if let Some(update) = &output.platform_output.accesskit_update {
            for (_, node) in &update.nodes {
                if let (Some(label), Some(bounds)) = (node.label(), node.bounds()) {
                    self.labels.insert(
                        label.to_owned(),
                        Rect::from_min_max(
                            pos2(bounds.x0 as f32, bounds.y0 as f32),
                            pos2(bounds.x1 as f32, bounds.y1 as f32),
                        ),
                    );
                }
            }
        }
        output.textures_delta.clear();
        self.button = button;
        picked
    }

    fn pointer(
        &mut self,
        at: Pos2,
        button: PointerButton,
        input: &TimeframePickerInput,
    ) -> Option<TimeframePick> {
        let event = |pressed| Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut picked = self.frame(vec![Event::PointerMoved(at)], input);
        picked = picked.or(self.frame(vec![event(true)], input));
        picked.or(self.frame(vec![event(false)], input))
    }

    fn click(&mut self, at: Pos2, input: &TimeframePickerInput) -> Option<TimeframePick> {
        self.pointer(at, PointerButton::Primary, input)
    }

    /// Opens the popover and lets it settle, so its field has the keyboard.
    fn open(&mut self, input: &TimeframePickerInput) {
        self.click(self.button.center(), input);
        for _ in 0..3 {
            self.frame(Vec::new(), input);
        }
    }

    fn is_open(&self) -> bool {
        egui::Popup::is_any_open(&self.ctx)
    }

    fn widget(&self, label: &str) -> Pos2 {
        self.labels
            .get(label)
            .unwrap_or_else(|| panic!("no widget {label:?} in {:?}", self.labels.keys()))
            .center()
    }

    fn type_text(&mut self, text: &str, input: &TimeframePickerInput) {
        self.frame(vec![Event::Text(text.to_owned())], input);
        self.frame(Vec::new(), input);
    }

    fn press(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        input: &TimeframePickerInput,
    ) -> Option<TimeframePick> {
        let event = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        };
        let picked = self.frame(vec![event(true)], input);
        picked.or(self.frame(vec![event(false)], input))
    }
}

#[test]
fn the_button_opens_the_picker_and_escape_closes_it() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    assert!(!harness.is_open());
    harness.open(&input);
    assert!(harness.is_open());
    assert_eq!(harness.press(Key::Escape, Modifiers::NONE, &input), None);
    harness.frame(Vec::new(), &input);
    assert!(!harness.is_open());
}

#[test]
fn return_charts_the_current_timeframe_while_the_field_is_empty() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    harness.open(&input);
    assert_eq!(
        harness.press(Key::Enter, Modifiers::NONE, &input),
        Some(TimeframePick::Chart(Timeframe::HOUR_1))
    );
}

#[test]
fn return_adds_and_charts_a_custom_interval_and_shift_return_also_stars_it() {
    let input = Harness::input(&[], &[]);
    let typed = custom(22, TimeUnit::Minute);
    let mut harness = Harness::new();
    harness.open(&input);
    harness.type_text("22m", &input);
    assert_eq!(
        harness.press(Key::Enter, Modifiers::NONE, &input),
        Some(TimeframePick::AddCustom {
            timeframe: typed,
            favorite: false
        })
    );

    let mut harness = Harness::new();
    harness.open(&input);
    harness.type_text("22m", &input);
    assert_eq!(
        harness.press(Key::Enter, Modifiers::SHIFT, &input),
        Some(TimeframePick::AddCustom {
            timeframe: typed,
            favorite: true
        })
    );
}

#[test]
fn return_does_nothing_for_text_that_is_no_timeframe() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    harness.open(&input);
    harness.type_text("60s", &input);
    assert_eq!(harness.press(Key::Enter, Modifiers::NONE, &input), None);
    assert!(harness.is_open(), "the picker stays for another try");
}

#[test]
fn the_arrows_move_the_highlight_and_return_charts_it() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    harness.open(&input);
    // From 1h, the next two entries are 2h and 3h.
    assert_eq!(harness.press(Key::ArrowDown, Modifiers::NONE, &input), None);
    assert_eq!(
        harness.press(Key::ArrowRight, Modifiers::NONE, &input),
        None
    );
    assert_eq!(
        harness.press(Key::Enter, Modifiers::NONE, &input),
        Some(TimeframePick::Chart(custom(3, TimeUnit::Hour)))
    );
}

#[test]
fn sideways_arrows_belong_to_the_field_once_it_has_text() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    harness.open(&input);
    harness.type_text("15", &input);
    harness.press(Key::ArrowRight, Modifiers::NONE, &input);
    assert_eq!(
        harness.press(Key::Enter, Modifiers::NONE, &input),
        Some(TimeframePick::Chart(Timeframe::MINUTE_15)),
        "the highlight stayed on what is typed"
    );
}

#[test]
fn typing_takes_the_highlight_back_from_the_arrows() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    harness.open(&input);
    harness.press(Key::ArrowDown, Modifiers::NONE, &input);
    harness.type_text("15", &input);
    assert_eq!(
        harness.press(Key::Enter, Modifiers::NONE, &input),
        Some(TimeframePick::Chart(Timeframe::MINUTE_15))
    );
}

#[test]
fn clicking_an_interval_charts_it_and_closes_the_picker() {
    let input = Harness::input(&[], &[]);
    let mut harness = Harness::new();
    harness.open(&input);
    let at = harness.widget("5-second candles");
    assert_eq!(
        harness.click(at, &input),
        Some(TimeframePick::Chart(Timeframe::SECOND_5))
    );
    harness.frame(Vec::new(), &input);
    assert!(!harness.is_open());
}

#[test]
fn the_star_changes_a_favorite_and_keeps_the_picker_open() {
    let mut harness = Harness::new();
    let timeframe = Timeframe::SECOND_5;
    let empty = Harness::input(&[], &[]);
    harness.open(&empty);
    let add = harness.widget("Add 5s to favorites");
    assert_eq!(
        harness.click(add, &empty),
        Some(TimeframePick::SetFavorite {
            timeframe,
            favorite: true
        })
    );
    let favorites = [timeframe];
    let starred = Harness::input(&favorites, &[]);
    harness.frame(Vec::new(), &starred);
    assert!(harness.is_open());
    let remove = harness.widget("Remove 5s from favorites");
    assert_eq!(
        harness.click(remove, &starred),
        Some(TimeframePick::SetFavorite {
            timeframe,
            favorite: false
        })
    );
    assert!(harness.is_open());
}

//! The interval menu shared by the chart toolbar and Pine Studio.

mod catalog;
mod keys;
mod state;
#[cfg(test)]
mod tests;
mod warning;

use super::search_box::compact_search_box;
use super::{self as kit, MenuRow, scroll};
use crate::i18n::tr;
use crate::model::labels;
use crate::ui::{icons::Icon, theme};
use catalog::Catalog;
use degenview_market_core::{Listing, Timeframe};
use eframe::egui::{self, Align, Id, Layout, Response, Sense, Ui, vec2};
use keys::Keys;
use state::{State, Typed};

const ROW_HEIGHT: f32 = 24.0;
const STAR_WIDTH: f32 = 24.0;

pub struct TimeframePickerInput<'a> {
    pub current: Timeframe,
    pub favorites: &'a [Timeframe],
    pub custom: &'a [Timeframe],
    /// The chart sources that will use the picked timeframe.
    pub sources: &'a [Listing],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeframePick {
    Chart(Timeframe),
    ChartAndFavorite(Timeframe),
    AddCustom {
        timeframe: Timeframe,
        favorite: bool,
    },
    SetFavorite {
        timeframe: Timeframe,
        favorite: bool,
    },
}

pub fn show(ui: &Ui, button: &Response, input: &TimeframePickerInput) -> Option<TimeframePick> {
    let popup_id = egui::Popup::default_response_id(button);
    let state_id = popup_id.with("timeframe-picker");
    if !egui::Popup::is_id_open(ui.ctx(), popup_id) {
        ui.data_mut(|data| data.remove::<State>(state_id));
        if !button.clicked() {
            return None;
        }
    }
    let mut state = ui
        .data(|data| data.get_temp::<State>(state_id))
        .unwrap_or_default();
    let catalog = Catalog::new(input.favorites, input.custom);
    let placeholder = tr!("Add custom timeframe…");
    let descriptions: Vec<_> = catalog.all().map(labels::timeframe_description).collect();
    let header_width = kit::menu_width_for(ui, &[placeholder], 0.0);
    let list_width = kit::menu_width_for(ui, &descriptions, 0.0)
        + STAR_WIDTH
        + scroll::visible_bar_style().allocated_width();
    let width = header_width.max(list_width);
    let anchor = *state.anchor.get_or_insert_with(|| button.into());
    let pick = kit::menu_popup(button)
        .anchor(anchor)
        .align(egui::RectAlign::BOTTOM_START)
        .gap(4.0)
        .width(width)
        .show(|ui| {
            kit::menu_scope(ui, 0.0);
            ui.set_width(width - kit::MENU_FRAME_MARGIN);
            body(
                ui,
                state_id.with("field"),
                &mut state,
                input,
                &catalog,
                placeholder,
            )
        })
        .and_then(|shown| shown.inner);
    ui.data_mut(|data| data.insert_temp(state_id, state));
    pick
}

fn body(
    ui: &mut Ui,
    field_id: Id,
    state: &mut State,
    input: &TimeframePickerInput,
    catalog: &Catalog,
    placeholder: &str,
) -> Option<TimeframePick> {
    let keys = Keys::read(ui.ctx(), state.query.is_empty());
    let moved = keys.step.and_then(|step| {
        state
            .highlighted(input.current)
            .and_then(|from| catalog.step(from, step))
    });
    if let Some(timeframe) = moved {
        state.moved = Some(timeframe);
    }

    let field = compact_search_box(
        ui,
        Icon::Plus,
        &mut state.query,
        false,
        placeholder,
        field_id,
        !state.focused_once,
    );
    state.focused_once = true;
    if field.changed || field.cleared {
        state.moved = None;
    }

    let highlighted = state.highlighted(input.current);
    let typed = Typed::read(&state.query);
    let mut pick = match typed {
        Typed::Valid(timeframe) if !catalog.contains(timeframe) => {
            let label = tr!("Add {timeframe}", timeframe = timeframe);
            let row = kit::menu_row(
                ui,
                MenuRow {
                    icon: Some(Icon::Plus),
                    focused: highlighted == Some(timeframe),
                    ..MenuRow::new(&label)
                },
            );
            row.clicked().then_some(TimeframePick::AddCustom {
                timeframe,
                favorite: false,
            })
        }
        Typed::Invalid(error) => {
            note(ui, &error.to_string());
            None
        }
        Typed::Empty | Typed::Valid(_) => None,
    };
    if let Some(warning) =
        highlighted.and_then(|timeframe| warning::cannot_chart(input.sources, timeframe))
    {
        note(ui, &warning);
    }
    kit::menu_separator(ui);

    let list_pick = rows(ui, input, catalog, highlighted, moved);
    pick = pick.or(list_pick);
    if let Some(timeframe) = highlighted
        && (keys.favorite || keys.chart)
    {
        pick = Some(
            if typed == Typed::Valid(timeframe) && !catalog.contains(timeframe) {
                TimeframePick::AddCustom {
                    timeframe,
                    favorite: keys.favorite,
                }
            } else if keys.favorite {
                TimeframePick::ChartAndFavorite(timeframe)
            } else {
                TimeframePick::Chart(timeframe)
            },
        );
    }
    if keys.close || pick.is_some_and(|pick| !matches!(pick, TimeframePick::SetFavorite { .. })) {
        ui.close();
    }
    pick
}

fn rows(
    ui: &mut Ui,
    input: &TimeframePickerInput,
    catalog: &Catalog,
    highlighted: Option<Timeframe>,
    moved: Option<Timeframe>,
) -> Option<TimeframePick> {
    let output = ui
        .scope(|ui| {
            scroll::keep_bars_visible(ui);
            egui::ScrollArea::vertical()
                .id_salt("intervals")
                .max_height(kit::MENU_MAX_HEIGHT)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut pick = None;
                    for (section, timeframes) in catalog.sections() {
                        kit::menu_heading(ui, catalog::title(*section));
                        for &timeframe in timeframes {
                            let favorite = input.favorites.contains(&timeframe);
                            let description = labels::timeframe_description(timeframe);
                            let (response, star) = interval_row(
                                ui,
                                timeframe,
                                MenuRow {
                                    checked: input.current == timeframe,
                                    focused: highlighted == Some(timeframe),
                                    ..MenuRow::new(&description)
                                },
                                favorite,
                            );
                            if moved == Some(timeframe) {
                                response.scroll_to_me(Some(Align::Center));
                            }
                            if star {
                                pick = Some(TimeframePick::SetFavorite {
                                    timeframe,
                                    favorite: !favorite,
                                });
                            } else if response.clicked() {
                                pick = Some(TimeframePick::Chart(timeframe));
                            }
                        }
                    }
                    pick
                })
        })
        .inner;
    let beyond = scroll::Beyond::of(
        output.state.clamped_offset().y,
        output.content_size.y,
        output.inner_rect.height(),
    );
    scroll::fade_edges(ui.painter(), output.inner_rect, kit::menu_fill(), beyond);
    output.inner
}

fn interval_row(
    ui: &mut Ui,
    timeframe: Timeframe,
    row: MenuRow<'_>,
    favorite: bool,
) -> (Response, bool) {
    let width = ui.available_width() - STAR_WIDTH;
    let (row, star) = ui
        .horizontal(|ui| {
            let row = ui
                .allocate_ui_with_layout(
                    vec2(width, ROW_HEIGHT),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(width);
                        kit::menu_row(ui, row)
                    },
                )
                .inner;
            let (rect, _) = ui.allocate_exact_size(vec2(STAR_WIDTH, ROW_HEIGHT), Sense::hover());
            let tip = if favorite {
                tr!("Remove {timeframe} from favorites", timeframe = timeframe)
            } else {
                tr!("Add {timeframe} to favorites", timeframe = timeframe)
            };
            let star = kit::hover_button(
                ui,
                rect,
                ui.scope_id().with(("timeframe-favorite", timeframe)),
                if favorite { Icon::StarFill } else { Icon::Star },
                &tip,
                true,
                true,
            );
            (row, star)
        })
        .inner;
    (row, star.clicked())
}

fn note(ui: &mut Ui, message: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(kit::HEADING_INSET);
        ui.add(
            egui::Label::new(kit::text(
                message,
                kit::size::CAPTION,
                kit::REGULAR,
                theme::text_secondary(),
            ))
            .wrap(),
        );
    });
    ui.add_space(4.0);
}

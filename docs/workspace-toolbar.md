# Workspace toolbar

The flat bar is shared by every tab kind. `src/ui/kit/bar/` is the engine: `Button`, `Item`, the
measuring, `arrange`, painting and `show`, generic over a click action `A` and a popup key `M` (a
button with `with_menu(key)` gets that key handed to the caller's `popup` callback once it is
drawn, only while enabled). `kit::bar::HEIGHT` (44) is the height of every tab's bar, on
`theme::chrome()`; the chart's toolbar, the Portfolio's (`ui/portfolio/tab/bar.rs`, see
[Portfolio page](portfolio-page.md)) and the Pine Studio's (`pine_studio/bar.rs`) differ only in
their items, so switching tabs never changes the window's chrome. `show_column` lays the same items
out down a narrow rail instead (below). Button ids are scoped by the
panel's `ui.id()`. Do not draw a tab's top controls with anything else.

**Pine Studio bar.** Left: market button (name,
then the last price and change as quiet text; opens the market picker, `preview::market_picker`) |
timeframe dropdown (the same [picker](#timeframe-picker) as the chart
toolbar's; its warning line looks at the preview chart's source) | script button (a document glyph, the open script's name or
"Scripts", a chevron; `keep_label`, so the name stays when the bar narrows). The script button
opens the script picker (⌃⌘S / Ctrl+B), the only way to list, open, rename or
delete scripts: the sidebar that held them is gone. It is the chart tab's
[indicator picker](indicator-picker.md#in-pine-studio) with Pine Studio's host
(`library::picker`). The market and timeframe act on the preview chart and are disabled with no open
script or a hidden chart; the script button is always enabled. The right run is empty. The market and timeframe used to sit in a
52 pt strip over the preview chart; that strip is gone.

**Pine Studio editor rail** (`pine_studio/rail.rs`). A 41 pt column (`rail::WIDTH`, a right
`egui::Panel` on `theme::chrome()`, its egui separator the only edge) down the right of the code
editor, drawn with `kit::bar::show_column`: the same `Button`s and `paint_button` as the bar, icon
only, centred, with a short horizontal hairline for `Item::Separator`. Top to bottom: assistant,
profiler (tinted when it needs attention) and debugger | preview-chart position menu (the icon
follows the position; opens to the left of the rail) and the preview toggle. It spans the whole
editor column (code, assistant and debugger panels) and never reaches over the preview chart, so
with the chart left of the code it is the window's right edge, and above or below it sits beside the
code only. It is shown whenever a script is open.

**Pine Studio menu strip** (`pine_studio/menu_bar/`). A 28 pt strip on `theme::chrome()` (its egui
separator the only edge) under the bar, at the top of the editor column: left of the rail, over the
code and the assistant and debugger panels, never over the preview chart. Three flat text titles,
File, Edit, View and Theme, with the bar's hover and lit tints, and at its right end the editor's problems
chip (`editor::status::ProblemsChip`; the status strip under the code keeps only the changed-line
counts and notices, and has no Save button). The titles open fitted pull-downs
(`kit::fitted_menu_rows`, shortcut column included) and, while one is up, pointing at another title
opens that one. Theme lists the editor's themes (Automatic, the built-ins, your own; the worn one
checked, the list scrolling when long) and ends in "Configure Themes…", which opens Settings on the
Pine Studio page. It is how every right-click menu of the studio is reached without a right-click: see
[Pine and Pine Studio](agent-guides/pine.md#editor).

**View menu (macOS).** Between Edit and Window: Pine Studio and Portfolio
(`NativeCommand::OpenPineStudio` / `OpenPortfolio`), each opening its one tab or showing the open
one, like the chart toolbar's two buttons, which stay. Windows and Linux have no menu bar; the
buttons are their entry.

`src/ui/workspace/toolbar.rs` draws the bar above a tab's charts; `src/workspace/toolbar.rs` builds its
input and applies what it asks for. It is flat like TradingView's and LuxAlgo's: no capsules, a
faint tint on hover, hairline separators between groups, small corner radius.

## Layout

Empty space in the bar is part of the window's title bar (`window::chrome::title_bar`, shared
with the tab strip): a drag moves the window, a double-click maximizes or restores it. On macOS
the drag is started from the press itself (`native_bridge::drag_window`), not by
`ViewportCommand::StartDrag`, whose winit side passes the latest event and could make the window
jump sideways. Elsewhere every drag goes through
`chrome::start_window_drag`, which also tells egui the button was released: Wayland and X11 keep
that release, and egui would ignore the next drag. That holds
for every tab kind's bar, since they all go through `kit::bar::show`.

Left to right: symbol (the focused chart's market, opens the [symbol picker](symbol-picker.md)) and a
⊕ beside it that compares another market (the same picker in Compare mode as the chart settings'
Compare page, `open_compare_picker`; disabled where a chart cannot take one) |
favorite timeframes in increasing duration, with a dropdown at the right | Indicators | chart type | Replay, Alert | Undo, Redo. Right end, from the edge inwards: watchlist toggle, Object tree toggle (Alt+O), Market flow toggle | Pine Studio, Portfolio |
snapshot menu, chart settings, chart grid, layout menu.

- Every button is a `Button` (id, glyph, label, tooltip, enabled, lit, action). `measure` lays the
  labels out, `arrange` places the two runs, `paint_button` draws one. Tests use `arrange`, so the
  geometry they check is the one drawn.
- Width: when both runs with labels do not fit, the Indicators label drops and the
  icons stay (Replay and Alert are icon only at every width, their tooltips name them); a button without an icon keeps its text. As space tightens, favorites give way from the right,
  keeping the current timeframe and its dropdown visible. If the runs still collide, the right run
  drops buttons from its left end, starting with the layout menu. The chart grid button stays available for grid presets and linking. At the minimum window width
  (960), intervals without room remain available in the dropdown.
- The colours are neutral (`kit::primary` tints, `text_primary` / `text_secondary` /
  `text_tertiary`); the only colour is Replay's orange while a replay is open (state, not a control).
- `replay/bar.rs` (the strip under the toolbar while a replay is open) uses the same flat style: its
  `flat_tint` is the toolbar's hover/pressed tint at the same radius. Its one solid control, the
  start row's main action, is still inked like the label colour.

## Timeframe picker

The chart toolbar starts with 1m, 3m, 5m, 15m, 30m, 45m, 1h, 4h and 1D. Click a favorite
to change the whole tab's timeframe and announce the change through Tab Linking. The active
favorite is highlighted. An unstarred active interval appears beside the arrow.

- The arrow opens the same menu the Pine Studio uses (`ui/kit/timeframe_picker/`). Its rows group
  common and added intervals into seconds, minutes, hours, and days and up. Click the interval to
  chart it, or click its star to change the shared favorites. The menu stays open after a star edit.
- Type an interval such as `22m`, `3h` or `2D` in the field to add or select it. Return charts it,
  and ⇧Return charts and stars it. Clicking Add saves a new interval in the menu even if it is
  later unstarred. The arrows move between intervals and Escape closes the menu.
- The picker warns if a tab's market source or Pine Studio's preview source cannot draw the
  highlighted interval. The chart can still be switched, and displays its loading error if the
  source does not serve that timeframe.
- The portable `timeframePicker.favorites` setting stores favorites and custom intervals.
  The favorites are sorted by duration on read. Old `timeframePicker.pinned` values seed both
  lists when there is no new setting. `Store::timeframe_preferences_cached` shares the result
  across chart tabs and Pine Studio without re-reading it on every frame.

## What acts on what

- **Symbol** shows the focused market chart's name as its exchange writes it and never drops its label
  (`keep_label`) when the bar narrows; it is enabled with no chart (a pick then adds one). ⌘K / Ctrl+K
  does the same.
- **Chart type, Indicators, chart settings** act on the focused market chart
  (`ChartWorkspace::focused_market_chart`). They are disabled with none (empty tab, a portfolio card
  focused), the chart type for a line-only source, settings for a CoinMarketCap gauge, Indicators for a
  prediction market or a gauge (`DataSource::takes_indicators`). A card header has
  no chart-type button and no "+" any more; a card's title still opens its settings.
- **Replay** moved here from the tool rail (`ChartWorkspace::toggle_replay`); enabled with a market
  chart (CoinMarketCap excepted) or while a replay is open.
- **Undo / Redo** are the workspace's undo stacks (`undo.rs`), the same as the keyboard shortcut;
  disabled when the stack is empty. They also take back a replaced chart market.
- **Alert** starts a price alert on the focused chart's market (`create_alert_for_focused_chart`); it
  opens the alert editor, never saves one, and is disabled for a market with no price feed.
- **Chart grid** offers one shape for each count from 1 to 6 (`degenview_chart_core::grid::PRESETS`),
  TradingView's own; 3 and 5 give the first column 65% of the width. The focused chart takes the first
  place, the others follow down each column. Places left over are filled with copies of the focused
  market chart. Portfolio cards and CoinMarketCap gauges are never copied (`Chart::can_copy`), so a tab
  of those alone cannot grow, and a copy's drawing groups get ids of their own; charts left over are named and removed
  only once confirmed, since removing a chart has no Undo. The preset the grid is in is checked and
  picking it again changes nothing.
  With two or more market charts the menu has a second column, **Link charts**
  (`ui/workspace/link_charts.rs`, [what is linked](chart-sync.md)): a preset ends the menu, a switch
  leaves it open.
- **Snapshot** (camera, right of chart settings) opens the snapshot menu for the focused chart
  (`snapshot_menu::menu`). Both were buttons in each card's header, which now has neither. Its
  rows: Download image, Copy image, Select portion (a mode of the workspace, see
  [Snapshots](snapshots.md#select-portion); a selection opens the [Studio](snapshots.md#the-studio-window)), the hosted rows, then Configure Snapshots….
- The chart-type pick goes through `set_chart_type_for_mcp`, so the toolbar, the MCP tool and the
  menu share one rule.

## Verified and not

Unit tests cover favorite overflow and toolbar actions at several widths. The ignored
`gallery_of_the_toolbar` and `gallery_of_the_timeframe_picker` tests write previews when
`DEGENVIEW_GALLERY_DIR` is set.

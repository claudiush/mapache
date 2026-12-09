# Mapache UI Design System

Mapache's desktop interface lives in `crates/app/src/ui/`. Existing `crate::theme::*` call sites remain supported through the thin compatibility facade in `crates/app/src/theme.rs`, while all new UI work imports directly from `crate::ui::*`.

## Module Structure

| Module | Responsibility |
| --- | --- |
| `ui/tokens.rs` | Spacing, typography, radii, control heights, input/modal widths, strokes, `Status`, theme-aware `color::*`, and shared `diagram::*` palettes. |
| `ui/style.rs` | Font loading (`Inter`, `JetBrains Mono`, `Lucide`) and light/dark `egui::Visuals` setup. |
| `ui/state.rs` | Persisted section fold states (`is_open`, `set_open`) and per-panel preferences (`pref`, `set_pref`). |
| `ui/buttons.rs` | Five-tier button hierarchy, segmented controls (`segmented`, `segmented_pick`), `choice_group`, chips, icon buttons, and `switch`. |
| `ui/inputs.rs` | `search_field`, `Number` stepper/drag value, `commit_field`, `copy_block`, `text_viewer`, and `ellipsize`. |
| `ui/feedback.rs` | `notice`, `notice_raw`, `notice_with`, `alert_card`, `loading_row`, `empty_state`, `sign_in_prompt`, and `ResponseExt` tooltips. |
| `ui/forms.rs` | `form_grid`, `option_row`, `optional_combo`, and `percent_slider` (its number as wide as its widest, so dragging it never resizes a panel). |
| `ui/headers.rs` | `panel_title`, `group_title`, `group_gap`, `section_title*`, `collapsible*`, `info`, `more`, and `indent_marked`. |
| `ui/layout.rs` | `Scroll` builder (with top/bottom fade shadows and `ScrollOutputExt::overflows_y`), `virtual_rows`, and `table`. |
| `ui/lists.rs` | `row`, `row_sized`, `row_with` (`RowOpts` for soft selection, drag-reorder, and flash), `list_row`, `drop_line`, and `comment_row`. |
| `ui/chrome.rs` | Frames, `window`, `plain_window`, `maximizable_window`, `modal`, `confirm`, `dialog_title`, `dialog_buttons`, `inline_confirm`, pills (`pill`, `status_pill`, `warning_pill`), and `user_link`. |
| `ui/paint.rs` | Low-level rotated-text painting helpers (`turned`, `turned_origin`). |

## Design Tokens

### Spacing, Typography, Radii, and Sizing

- **Spacing (`ui::space`)**: `XS = 2`, `S = 4`, `M = 8`, `L = 12` (`MARGIN`), `XL = 16`. Never pass literal float gaps to `ui.add_space(...)`.
- **Type scale (`ui::size`)**: `MICRO = 10`, `SMALL = 11.5`, `MONO = 12`, `BODY = 13`, `SECTION = 13` (semibold), `TITLE = 15` (semibold), `ROW_ICON = 14`, `ICON = 15`, `TOOL_ICON = 18`.
- **Radii (`ui::radius`)**: `XS = 2`, `S = 3`, `M = 4` (`ROW_RADIUS`), `L = 6`, `PILL = 999`.
- **Control heights (`ui::control`)**: `ROW = 24`, `ROW_TALL = 30`, `BTN_TOOLBAR = 28`, `BTN_TOOL = 32`.
- **Widths (`ui::width`)**: `NUM_SM = 48`, `NUM_MD = 84`, `INPUT_SM = 160`, `INPUT_MD = 260`, `INPUT_LG = 320`, `MODAL_SM = 420`, `MODAL_MD = 480`, `MODAL_LG = 560`.

### Theme-Aware Colors

Every UI chrome color must come from a theme-aware function taking `ui: &egui::Ui` so both Dark and Light modes maintain accessible contrast:

- **Status ink & fills**: Use `ui::color::status_ink(ui, Status::*)` (or `ui::good(ui)`, `ui::warning(ui)`, `ui::error(ui)`) and `ui::color::status_fill(ui, Status::*)`. Never pass the bright map constants (`WARNING`, `ERROR`, `GOOD`) directly to `RichText::color(...)`.
- **Foreground accent indicators**: Because the default selection fill (`ACCENT`) is pure black in both themes, never draw foreground dots, strokes, or drop lines with `ui.visuals().selection.bg_fill`. Use `ui::indicator(ui)` (or `ui::color::accent_indicator(ui)`), which lightens automatically on dark panels.
- **Ink over arbitrary fills**: Use `ui::ink_on(fill)` whenever painting text or icons on top of dynamic colors (surface swatches, status circles, map tags).
- **Road diagrams and 2D canvases (`ui::diagram`)**: Use `asphalt(ui)`, `asphalt_edge(ui)`, `curb(ui)`, `marking_white()`, `marking_yellow()`, `sidewalk_path(ui)`, `selection_on_dark()`, `focus_on_dark()`, `canvas_bg(ui)`, `grid_minor(ui)`, `grid_major(ui)`, `grid_over_imagery(ui)`, `overlay_pill_bg()`, `overlay_pill_ink()`, `info_accent(ui)`, and `highlight_amber(ui)`.

## Component Conventions

### Buttons (Five-Tier Hierarchy)

1. **Primary CTA**: `ui::primary_button` / `ui::primary_button_if` (semibold emphasis) for the main forward action of a dialog or card.
2. **Destructive action**: `ui::destructive_button` / `ui::destructive_button_if` / `ui::destructive_small_button` (error ink) for irreversible removals or discards.
3. **Standard & segmented controls**: Standard `ui.button(...)` for secondary actions; `ui::segmented` / `ui::segmented_pick` (optionally inside `ui::choice_group`) for mutually exclusive option sets.
4. **Toolbar & icon buttons**: `ui::toolbar_button` for square toolbar/map buttons; `ui::icon_button` / `ui::icon_button_if` / `ui::row_icon_button_if` for frameless inline actions.
5. **Chips**: `ui::chip_button` and `ui::removable_chip` for compact tags and removable items.

### Feedback & State Presentation

- **`ui::notice` / `ui::notice_raw` / `ui::notice_with`**: Inline semantic message with icon and theme-aware color. `notice` translates via `tr_msg` once; use `notice_raw` for strings already translated with `tr` or `trf`.
- **`ui::alert_card`**: Full-width tinted card with a 1 pt semantic border for blocking warnings (autosave recovery, upload conflicts).
- **`ui::loading_row` / `ui::empty_state` / `ui::sign_in_prompt`**: Standard spinner+hint row, wrapped muted empty copy, and OAuth sign-in prompt.
- **`ui::hint`**: Secondary helper text, counts, and subtitles (never used for errors).

### Windows, Modals, Confirmations, and Scrolling

- **Windows**: Use `ui::window` for standard floating windows and `ui::maximizable_window` for windows with a maximize/restore bar (never bare `egui::Window::new`).
- **Modals & confirmations**: Use `ui::modal` + `ui::dialog_title` + `ui::dialog_buttons` (Cancel on the left, actions on the right) and always handle `modal.should_close()` so `Escape` and outside clicks dismiss/refuse cleanly. Use `ui::confirm` for yes/no modal prompts and `ui::inline_confirm` for inline confirmation strips (Cancel left, action right).
- **Scrolling**: Use `ui::Scroll::vertical()` / `horizontal()` / `both()` (or `ui::text_viewer` for virtualized monospace logs/licenses) so every vertical scroll container paints consistent top/bottom edge-fade shadows.
- **Search & filter fields**: Use `ui::search_field` so every search box has a persistent leading search icon, a clear button when non-empty, and `Escape` to clear.
- **Persisted fold keys**: Always pass stable untranslated IDs (e.g. `"layers.data"`) to `ui::collapsible*` so saved fold state survives language changes.

## Automated Guardrails

Running `cargo test -p mapache-app` enforces these rules automatically:

- `ui::conventions::ui_conventions_enforced`: fails on raw `egui::Modal::new`, `egui::DragValue::new`, `egui::Window::new`, `egui::ScrollArea::vertical`, `egui::ScrollArea::both`, literal float `add_space(...)`, raw dark-mode status constants on `.color(...)`, and `.color(ui.visuals().selection.bg_fill)` outside `crates/app/src/ui/`.
- `ui::tokens::tests::tokens_maintain_contrast_in_both_themes`: verifies WCAG contrast ratios of core indicator, status, and diagram tokens in both Dark and Light modes.
- `icons::tests::all_referenced_icons_exist_in_font`: verifies every Lucide icon name referenced across `crates/` exists in `assets/fonts/lucide-codepoints.txt`.

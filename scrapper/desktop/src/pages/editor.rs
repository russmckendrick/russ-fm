//! Every field of a record, edited in place. Nothing is written until the changes to the
//! published files have been looked at.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::edit::{self, Edit, EditBody, Field, FileChange, Outcome as Edited};
use scrapper::workbench::Workbench;

use super::{diff, Kind, Tab};
use crate::desk::{self, Fault, Outcome};
use crate::format::{count, plural};
use crate::shell;
use crate::ui::{self, Loaded};

/// A table's cell.
type Cell = Entity<InputState>;

/// How a field is edited.
enum Control {
    /// Only its source can change it.
    Fixed,
    Line(Entity<InputState>),
    Block(Entity<TextareaState>),
    /// A table: its cells are made when it is opened, as a tracklist can have hundreds.
    Rows { rows: Vec<Vec<String>>, cells: Option<Vec<Vec<Cell>>>, scroll: UniformListScrollHandle },
}

struct Entry {
    field: Field,
    control: Control,
    _changes: Option<Subscription>,
}

pub struct Editor {
    kind: Kind,
    slug: SharedString,
    entries: Loaded<Vec<Entry>>,
    previewing: bool,
    problem: Option<SharedString>,
    scroll: ScrollHandle,
}

/// Apply edits to a record, or see what they would do.
async fn apply(workbench: Arc<Workbench>, kind: Kind, slug: String, body: EditBody) -> scrapper::workbench::Result<Edited> {
    match kind {
        Kind::Release => edit::edit_release(workbench, slug, body).await,
        Kind::Artist => edit::edit_artist(workbench, slug, body).await,
    }
}

/// Save one field straight away: a choice made with a button, where there is nothing to review.
pub fn save_field(kind: Kind, slug: &str, field: &'static str, text: String, cx: &App) -> impl Future<Output = Outcome<Edited>> + 'static {
    let slug = slug.to_string();
    let body = EditBody { edits: vec![Edit { field: field.into(), text: Some(text), rows: None }], save: true };
    desk::call(cx, move |wb| apply(wb, kind, slug, body))
}

impl Entry {
    fn new(field: Field, window: &mut Window, cx: &mut Context<Editor>) -> Self {
        let (control, changes) = match field.kind {
            "refresh" => (Control::Fixed, None),
            _ if !field.editable => (Control::Fixed, None),
            "structured" => (Control::Rows { rows: field.rows.clone().unwrap_or_default(), cells: None, scroll: UniformListScrollHandle::new() }, None),
            _ if field.multiline => {
                let state = cx.new(|cx| TextareaState::new(window, cx).default_value(field.value.clone()));
                let changes = cx.subscribe(&state, |_, _, event: &InputEvent, cx| changed(event, cx));
                (Control::Block(state), Some(changes))
            }
            _ => {
                let state = cx.new(|cx| InputState::new(window, cx).default_value(field.value.clone()));
                let changes = cx.subscribe(&state, |_, _, event: &InputEvent, cx| changed(event, cx));
                (Control::Line(state), Some(changes))
            }
        };
        Self { field, control, _changes: changes }
    }

    /// Its value as it stands on screen, when that isn't what is stored.
    fn edit(&self, cx: &App) -> Option<Edit> {
        let text = |value: SharedString| (value.as_ref() != self.field.value).then(|| Edit { field: self.field.key.into(), text: Some(value.to_string()), rows: None });
        match &self.control {
            Control::Fixed => None,
            Control::Line(state) => text(state.read(cx).value()),
            Control::Block(state) => text(state.read(cx).value()),
            Control::Rows { rows, cells, .. } => {
                let rows = cells.as_ref().map_or_else(|| rows.clone(), |cells| written(cells, cx));
                (Some(&rows) != self.field.rows.as_ref()).then(|| Edit { field: self.field.key.into(), text: None, rows: Some(rows) })
            }
        }
    }
}

fn changed(event: &InputEvent, cx: &mut Context<Editor>) {
    if matches!(event, InputEvent::Change) {
        cx.notify();
    }
}

fn written(cells: &[Vec<Cell>], cx: &App) -> Vec<Vec<String>> {
    cells.iter().map(|row| row.iter().map(|cell| cell.read(cx).value().to_string()).collect()).collect()
}

fn hint(field: &Field) -> Option<&'static str> {
    match field.kind {
        "date" => Some("A year, a month (1986-02) or a day (1986-02-17)"),
        "csv" => Some("Separated by commas"),
        "service" => Some("A link or an ID, looked up when you review the changes. Leave it empty to remove the match."),
        "int" => Some("A whole number"),
        _ => None,
    }
}

impl Editor {
    pub fn new(kind: Kind, slug: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut editor = Self { kind, slug, entries: Loaded::Loading, previewing: false, problem: None, scroll: ScrollHandle::new() };
        editor.refresh(window, cx);
        editor
    }

    pub fn unsaved(&self, cx: &App) -> bool {
        self.entries.ready().is_some_and(|entries| entries.iter().any(|e| e.edit(cx).is_some()))
    }

    /// Read the record again. A field being edited keeps what has been typed.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (kind, slug) = (self.kind, self.slug.to_string());
        let fields = desk::read(cx, move |wb| {
            Ok(match kind {
                Kind::Release => edit::release_fields(&edit::release_record(wb, &slug)?),
                Kind::Artist => edit::artist_fields(&edit::artist_record(wb, &slug)?),
            })
        });
        cx.spawn_in(window, async move |editor, cx| {
            let fields = fields.await;
            let _ = editor.update_in(cx, |editor, window, cx| {
                match fields {
                    Err(fault) => editor.entries = Loaded::Failed(fault),
                    Ok(read) => {
                        let mut kept = match std::mem::replace(&mut editor.entries, Loaded::Loading) {
                            Loaded::Ready(entries) => entries,
                            _ => Vec::new(),
                        };
                        kept.retain(|e| e.edit(cx).is_some());
                        let entries = read.fields.into_iter().map(|field| match kept.iter().position(|k| k.field.key == field.key) {
                            Some(at) => Entry { field, ..kept.swap_remove(at) },
                            None => Entry::new(field, window, cx),
                        });
                        editor.entries = Loaded::Ready(entries.collect());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn edits(&self, cx: &App) -> Vec<Edit> {
        self.entries.ready().into_iter().flatten().filter_map(|e| e.edit(cx)).collect()
    }

    fn undo(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Loaded::Ready(entries) = &mut self.entries
            && let Some(entry) = entries.get_mut(at)
        {
            *entry = Entry::new(entry.field.clone(), window, cx);
            cx.notify();
        }
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Loaded::Ready(entries) = &mut self.entries {
            for entry in entries.iter_mut() {
                if entry.edit(cx).is_some() {
                    *entry = Entry::new(entry.field.clone(), window, cx);
                }
            }
        }
        self.problem = None;
        cx.notify();
    }

    fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edits = self.edits(cx);
        if edits.is_empty() || self.previewing {
            return;
        }
        (self.previewing, self.problem) = (true, None);
        cx.notify();
        let (kind, slug, body) = (self.kind, self.slug.to_string(), EditBody { edits: edits.clone(), save: false });
        let outcome = desk::call(cx, move |wb| apply(wb, kind, slug, body));
        cx.spawn_in(window, async move |editor, cx| {
            let outcome = outcome.await;
            let _ = editor.update_in(cx, |editor, window, cx| {
                editor.previewing = false;
                match outcome {
                    Ok(Edited::Preview { files, notes, .. }) => Review::open(cx.entity(), edits, files, notes, window, cx),
                    Ok(Edited::Saved { .. }) => {}
                    Err(fault) => editor.problem = Some(fault.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The reviewed edits have been written.
    fn saved(&mut self, slug: String, releases: Option<usize>, entries: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.discard(window, cx);
        let mut told = format!("collection.json has {} records", count(entries as i64));
        if let Some(n) = releases.filter(|n| *n > 0) {
            told = format!("{} rewritten too. {told}", plural(n, "record page"));
        }
        window.push_notification(Notification::success(told).title("Saved"), cx);
        if slug != self.slug.as_ref() {
            shell::replace(self.kind.route(&slug, Tab::Edit), window, cx);
        }
        shell::changed(window, cx);
    }

    // --- tables -------------------------------------------------------------

    fn table(&mut self, at: usize) -> Option<&mut Control> {
        match &mut self.entries {
            Loaded::Ready(entries) => entries.get_mut(at).map(|e| &mut e.control),
            _ => None,
        }
    }

    fn open_table(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Control::Rows { rows, cells, .. }) = self.table(at) {
            *cells = Some(rows.iter().map(|row| row.iter().map(|text| cell(text, window, cx)).collect()).collect());
            cx.notify();
        }
    }

    fn close_table(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(Control::Rows { rows, cells, .. }) = self.table(at)
            && let Some(open) = cells.take()
        {
            *rows = written(&open, cx);
            cx.notify();
        }
    }

    fn change_rows(&mut self, at: usize, change: impl FnOnce(&mut Vec<Vec<Cell>>), cx: &mut Context<Self>) {
        if let Some(Control::Rows { cells: Some(cells), .. }) = self.table(at) {
            change(cells);
            cx.notify();
        }
    }

    fn rows(&self, at: usize, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let Control::Rows { rows, cells, scroll } = &entry.control else { return div().into_any_element() };
        let columns = entry.field.columns.clone().unwrap_or_default();
        let Some(open) = cells else {
            let first = rows.iter().take(3).map(|r| r.iter().filter(|c| !c.is_empty()).cloned().collect::<Vec<_>>().join("  ")).collect::<Vec<_>>().join("\n");
            return h_flex()
                .items_start()
                .gap_3()
                .child(div().flex_1().min_w_0().line_clamp(3).text_color(cx.theme().muted_foreground).child(SharedString::from(first)))
                .child(
                    Button::new(("open-rows", at))
                        .small()
                        .label(if rows.is_empty() { "Add rows".to_string() } else { format!("Edit {}", plural(rows.len(), "row")) })
                        .on_click(cx.listener(move |editor, _, window, cx| editor.open_table(at, window, cx))),
                )
                .into_any_element();
        };
        // Titles and addresses need the room; positions and times don't.
        let share = |name: &str| if ["Title", "URL", "Name", "Artists", "Role", "Description"].iter().any(|w| name.contains(w)) { 4. } else if name.contains("ID") { 1.6 } else { 1. };
        let total: f32 = columns.iter().map(|c| share(c)).sum();
        let widths: Rc<Vec<f32>> = Rc::new(columns.iter().map(|c| share(c) / total).collect());
        let (count, width) = (open.len(), columns.len());
        let names = columns.clone();
        let shown = widths.clone();
        ui::panel(cx)
            .child(
                h_flex()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .children(columns.iter().zip(widths.iter()).map(|(name, share)| ui::note(*name, cx).flex_basis(relative(*share)).min_w_0().px_2().truncate()))
                    .child(div().w(rems(5.)).flex_none()),
            )
            .child(
                uniform_list(
                    ("rows", at),
                    count,
                    cx.processor(move |editor: &mut Self, range: Range<usize>, _, cx| {
                        let Some(Control::Rows { cells: Some(cells), .. }) = editor.table(at) else { return Vec::new() };
                        let these: Vec<(usize, Vec<Cell>)> = range.filter_map(|r| Some((r, cells.get(r)?.clone()))).collect();
                        these
                            .into_iter()
                            .map(|(r, row)| {
                                let act = |id: &'static str, icon, says: &'static str| ui::icon_button((id, r), icon, says).xsmall().tab_stop(false);
                                h_flex()
                                    .w_full()
                                    .gap_1()
                                    .px_2()
                                    .py_0p5()
                                    .children(row.iter().enumerate().map(|(c, state)| {
                                        let label = format!("{} {}", names.get(c).copied().unwrap_or_default(), r + 1);
                                        div().flex_basis(relative(shown.get(c).copied().unwrap_or_default())).min_w_0().child(Input::new(state).small().aria_label(label))
                                    }))
                                    .child(
                                        h_flex()
                                            .w(rems(5.))
                                            .flex_none()
                                            .justify_end()
                                            .child(act("up", IconName::ArrowUp, "Move up").disabled(r == 0).on_click(cx.listener(move |e, _, _, cx| e.change_rows(at, |rows| rows.swap(r, r - 1), cx))))
                                            .child(act("down", IconName::ArrowDown, "Move down").disabled(r + 1 == count).on_click(cx.listener(move |e, _, _, cx| e.change_rows(at, |rows| rows.swap(r, r + 1), cx))))
                                            .child(act("remove", IconName::X, "Remove").on_click(cx.listener(move |e, _, _, cx| {
                                                e.change_rows(at, |rows| drop(rows.remove(r)), cx);
                                            }))),
                                    )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .h(rems((count as f32 * 2.1).clamp(2.2, 24.)))
                .track_scroll(scroll),
            )
            .child(
                h_flex()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(Button::new(("add-row", at)).small().icon(Icon::new(IconName::Plus)).label("Add a row").on_click(cx.listener(move |editor, _, window, cx| {
                        let row: Vec<Cell> = (0..width).map(|_| cell("", window, cx)).collect();
                        if let Some(first) = row.first() {
                            first.update(cx, |cell, cx| cell.focus(window, cx));
                        }
                        editor.change_rows(at, |rows| rows.push(row), cx);
                        if let Some(Control::Rows { scroll, .. }) = editor.table(at) {
                            scroll.scroll_to_bottom();
                        }
                    })))
                    .child(Button::new(("close-rows", at)).small().label("Done").on_click(cx.listener(move |editor, _, _, cx| editor.close_table(at, cx)))),
            )
            .into_any_element()
    }

    fn entry(&self, at: usize, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (field, edited) = (&entry.field, entry.edit(cx).is_some());
        let control = match &entry.control {
            Control::Fixed => div().py_1().text_color(theme.muted_foreground).child(SharedString::from(if field.value.is_empty() { "—".to_string() } else { field.value.clone() })).into_any_element(),
            Control::Line(state) => Input::new(state).id(field.key).small().aria_label(field.label).into_any_element(),
            Control::Block(state) => {
                let lines = (state.read(cx).value().chars().count() as f32 / 95.).ceil().clamp(3., 12.);
                Textarea::new(state).h(rems(lines * 1.3 + 1.)).aria_label(field.label).into_any_element()
            }
            Control::Rows { .. } => self.rows(at, entry, cx),
        };
        let (kind, slug, key) = (self.kind, self.slug.clone(), field.key);
        let label = field.label;
        ui::row(at == 0, cx)
            .items_start()
            .py_2p5()
            .when(edited, |r| r.bg(cx.theme().warning.opacity(0.07)))
            .child(
                v_flex()
                    .w(rems(10.))
                    .flex_none()
                    .pt(px(3.))
                    .child(div().text_sm().child(label))
                    .when(!field.present, |v| v.child(ui::note("Empty", cx)))
                    .when(edited, |v| v.child(ui::note("Not saved", cx).text_color(cx.theme().warning))),
            )
            .child(v_flex().flex_1().min_w_0().gap_1().text_sm().child(control).children(hint(field).filter(|_| field.editable).map(|h| ui::note(h, cx))))
            .child(
                h_flex()
                    .w(rems(3.8))
                    .flex_none()
                    .justify_end()
                    .when(edited, |h| h.child(ui::icon_button(("undo", at), IconName::Undo2, format!("Put {label} back")).on_click(cx.listener(move |editor, _, window, cx| editor.undo(at, window, cx)))))
                    .when(field.refreshable, |h| {
                        h.child(ui::icon_button(("fetch", at), IconName::RefreshCw, format!("Fetch {label} again and save it")).on_click(move |_, window, cx| {
                            let slug = slug.clone();
                            desk::start(window, cx, move |wb| wb.refresh_field(kind.name(), &slug, key));
                        }))
                    }),
            )
    }
}

fn cell(text: &str, window: &mut Window, cx: &mut Context<Editor>) -> Cell {
    let state = cx.new(|cx| InputState::new(window, cx).default_value(text.to_string()));
    // Kept for as long as the cell is.
    cx.subscribe(&state, |_, _, event: &InputEvent, cx| changed(event, cx)).detach();
    state
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = match &self.entries {
            Loaded::Loading => return v_flex().child(ui::loading("Reading the record", cx)),
            Loaded::Failed(fault) if fault.not_found => {
                return v_flex().child(ui::empty(IconName::Database, "Not in the database", "It has a page on the site, but the scrapper doesn’t hold it. Fetch it from Discogs to edit it here.", cx));
            }
            Loaded::Failed(fault) => {
                let editor = cx.weak_entity();
                return v_flex().child(ui::failed(
                    fault,
                    move |window, cx| {
                        let _ = editor.update(cx, |editor, cx| editor.refresh(window, cx));
                    },
                    cx,
                ));
            }
            Loaded::Ready(entries) => entries,
        };
        let edited = entries.iter().filter(|e| e.edit(cx).is_some()).count();
        let rows: Vec<AnyElement> = entries.iter().enumerate().map(|(at, entry)| self.entry(at, entry, cx).into_any_element()).collect();
        let theme = cx.theme();
        v_flex().size_full().child(ui::scroller("fields", &self.scroll, ui::panel(cx).children(rows))).when(edited > 0, |v| {
            v.child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.popover)
                    .child(div().text_sm().child(format!("{} not saved", plural(edited, "change"))))
                    .child(div().flex_1().min_w_0().text_sm().truncate().text_color(theme.danger).children(self.problem.clone()))
                    .child(Button::new("discard").label("Discard").on_click(cx.listener(|editor, _, window, cx| editor.discard(window, cx))))
                    .child(Button::new("review").primary().label("Review changes…").loading(self.previewing).on_click(cx.listener(|editor, _, window, cx| editor.preview(window, cx)))),
            )
        })
    }
}

/// What the edits would write, and the button that writes it.
struct Review {
    editor: Entity<Editor>,
    edits: Vec<Edit>,
    files: Vec<FileChange>,
    notes: Vec<String>,
    saving: bool,
    problem: Option<SharedString>,
    focus: FocusHandle,
}

impl Review {
    fn open(editor: Entity<Editor>, edits: Vec<Edit>, files: Vec<FileChange>, notes: Vec<String>, window: &mut Window, cx: &mut App) {
        let review = cx.new(|cx| Review { editor, edits, files, notes, saving: false, problem: None, focus: cx.focus_handle() });
        // On the dialog rather than a button, so that Return saves.
        let focus = review.read(cx).focus.clone();
        ui::open_form("Review changes", px(760.), review, focus, window, cx);
    }
}

impl ui::Form for Review {
    fn busy(&self) -> bool {
        self.saving
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        (self.saving, self.problem) = (true, None);
        cx.notify();
        let editor = self.editor.read(cx);
        let (kind, slug, body) = (editor.kind, editor.slug.to_string(), EditBody { edits: self.edits.clone(), save: true });
        let outcome = desk::call(cx, move |wb| apply(wb, kind, slug, body));
        cx.spawn_in(window, async move |review, cx| {
            let outcome: Result<Edited, Fault> = outcome.await;
            let _ = review.update_in(cx, |review, window, cx| {
                review.saving = false;
                match outcome {
                    Ok(Edited::Saved { slug, releases_rewritten, collection_entries, .. }) => {
                        window.close_dialog(cx);
                        review.editor.update(cx, |editor, cx| editor.saved(slug, releases_rewritten, collection_entries, window, cx));
                    }
                    Ok(Edited::Preview { .. }) => {}
                    Err(fault) => review.problem = Some(fault.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tall = window.viewport_size().height * 0.5;
        let theme = cx.theme();
        v_flex()
            .track_focus(&self.focus)
            .pt_2()
            .gap_4()
            .child(
                v_flex()
                    .id("changes")
                    .max_h(tall)
                    .overflow_y_scroll()
                    .gap_3()
                    .children(self.notes.iter().map(|n| h_flex().items_start().gap_2().child(Icon::new(IconName::Info).size_4().mt(px(2.)).flex_none().text_color(theme.muted_foreground)).child(div().flex_1().min_w_0().text_sm().child(SharedString::from(n.clone())))))
                    .children(self.files.iter().map(|f| diff::file(f, cx))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_sm().text_color(theme.danger).children(self.problem.clone()))
                    .child(Button::new("keep-editing").label("Keep editing").disabled(self.saving).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("save").primary().label("Save").loading(self.saving).on_click(cx.listener(|review, _, window, cx| ui::Form::submit(review, window, cx)))),
            )
    }
}

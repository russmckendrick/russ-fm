//! A job's question, asked on whatever screen is showing: which match is the right one, or
//! whether a description will do.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::jobs::{PromptAnswer, PromptView};

use crate::{desk, ui};

actions!(question, [Choose, Next, Previous, Skip]);

const CONTEXT: &str = "Question";

pub fn bind_keys(cx: &mut App) {
    // Not while the context for a description is being typed.
    let here = Some("Question && !Input");
    cx.bind_keys([
        KeyBinding::new("up", Previous, here),
        KeyBinding::new("down", Next, here),
        KeyBinding::new("enter", Choose, here),
        KeyBinding::new("escape", Skip, here),
    ]);
}

pub struct QuestionPanel {
    /// The job, and what it asks.
    asked: Option<(u64, PromptView)>,
    selected: usize,
    context: Entity<TextareaState>,
    /// A new description has been asked for and hasn't come back.
    writing: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _store: Subscription,
}

impl QuestionPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        Self {
            asked: None,
            selected: 0,
            context: cx.new(|cx| TextareaState::new(window, cx).placeholder("For example: the 2016 remaster, not the original pressing")),
            writing: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _store: cx.observe_in(&store, window, |panel, _, window, cx| panel.look(window, cx)),
        }
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = desk::store(cx).read(cx).question().map(|(job, prompt)| (job.id, prompt.clone()));
        let same = match (&self.asked, &asked) {
            (Some((job, old)), Some((other, new))) => job == other && old.id() == new.id(),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let first = self.asked.is_none();
        self.asked = asked;
        (self.selected, self.writing) = (0, false);
        self.scroll.set_offset(point(px(0.), px(0.)));
        if let Some((_, PromptView::Describe { context, .. })) = &self.asked {
            let context = context.clone();
            self.context.update(cx, |state, cx| state.set_value(context, window, cx));
        }
        if self.asked.is_some() {
            // Ready for the arrow keys, unless something is being typed.
            if (first && !window.has_focused_input(cx)) || self.focus.contains_focused(window, cx) {
                self.focus.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn answer(&mut self, answer: PromptAnswer, cx: &mut Context<Self>) {
        if let Some((job, prompt)) = &self.asked {
            let (job, prompt) = (*job, prompt.id());
            self.writing = matches!(answer, PromptAnswer::Generate { .. });
            desk::store(cx).clone().update(cx, |store, cx| store.answer(job, prompt, answer, cx));
            cx.notify();
        }
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        match &self.asked {
            Some((_, PromptView::Pick { rows, .. })) if !rows.is_empty() => self.answer(PromptAnswer::Pick { index: Some(self.selected) }, cx),
            Some((_, PromptView::Describe { preview, .. })) if !preview.is_empty() && !self.writing => self.answer(PromptAnswer::Accept, cx),
            _ => {}
        }
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        match &self.asked {
            Some((_, PromptView::Pick { .. })) => self.answer(PromptAnswer::Pick { index: None }, cx),
            Some((_, PromptView::Describe { .. })) => self.answer(PromptAnswer::Skip, cx),
            None => {}
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some((_, PromptView::Pick { rows, .. })) = &self.asked {
            self.selected = self.selected.saturating_add_signed(by).min(rows.len().saturating_sub(1));
            self.scroll.scroll_to_item(self.selected);
            cx.notify();
        }
    }

    fn matches(&self, header: &[String], rows: &[Vec<String>], cx: &mut Context<Self>) -> impl IntoElement {
        // Columns as wide as what is in them, within reason.
        let widest = |i: usize| rows.iter().filter_map(|r| r.get(i)).chain(header.get(i)).map(|c| c.chars().count()).max().unwrap_or(1);
        let weights: Vec<f32> = (0..header.len()).map(|i| widest(i).clamp(5, 38) as f32).collect();
        let total: f32 = weights.iter().sum();
        let cells = move |cells: &[String]| {
            let weights = weights.clone();
            cells
                .iter()
                .enumerate()
                .map(move |(i, cell)| div().flex_basis(relative(weights.get(i).copied().unwrap_or(5.) / total)).min_w_0().truncate().child(SharedString::from(cell.clone())))
                .collect::<Vec<_>>()
        };
        let number = |n: String| div().w_6().flex_none().text_right().child(n);
        let quiet = cx.theme().muted_foreground;
        v_flex()
            .min_h_0()
            .text_sm()
            .child(h_flex().gap_3().px_3().py_1p5().text_xs().text_color(quiet).child(number("".into())).children(cells(header)))
            .child(
                ui_panel_list("matches", &self.scroll).children(rows.iter().enumerate().map(|(i, row)| {
                    let chosen = i == self.selected;
                    h_flex()
                        .id(("match", i))
                        .gap_3()
                        .px_3()
                        .py_1p5()
                        .rounded(cx.theme().radius)
                        .role(Role::ListBoxOption)
                        .aria_selected(chosen)
                        .aria_label(row.join(", "))
                        .when(chosen, |r| r.bg(cx.theme().list_active))
                        .when(!chosen, |r| r.hover(|s| s.bg(cx.theme().list_hover)))
                        .on_click(cx.listener(move |panel, event: &ClickEvent, window, cx| {
                            panel.selected = i;
                            panel.focus.focus(window, cx);
                            if event.click_count() == 2 {
                                panel.choose(cx);
                            }
                            cx.notify();
                        }))
                        .child(number((i + 1).to_string()).text_color(quiet))
                        .children(cells(row))
                })),
            )
    }

    fn description(&self, preview: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let text = if preview.is_empty() { "No description yet. Add some context and write one.".to_string() } else { preview.to_string() };
        h_flex()
            .items_stretch()
            .gap_4()
            .min_h_0()
            .child(
                div()
                    .id("description")
                    .flex_1()
                    .min_w_0()
                    .max_h(rems(14.))
                    .overflow_y_scroll()
                    .text_sm()
                    .when(preview.is_empty(), |d| d.text_color(cx.theme().muted_foreground))
                    .child(SharedString::from(text)),
            )
            .child(
                v_flex()
                    .w(rems(20.))
                    .flex_none()
                    .gap_1()
                    .child(ui::note("Context for Perplexity", cx))
                    .child(Textarea::new(&self.context).h(rems(6.)).aria_label("Context for Perplexity")),
            )
    }
}

fn ui_panel_list(id: &'static str, scroll: &ScrollHandle) -> Stateful<Div> {
    v_flex().id(id).role(Role::ListBox).max_h(rems(15.)).overflow_y_scroll().track_scroll(scroll)
}

impl Render for QuestionPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((_, prompt)) = self.asked.clone() else { return div().into_any_element() };
        let (question, body, commit) = match &prompt {
            PromptView::Pick { prompt, header, rows, .. } => {
                let commit = Button::new("choose").primary().label(format!("Use number {}", self.selected + 1)).disabled(rows.is_empty()).on_click(cx.listener(|panel, _, _, cx| panel.choose(cx)));
                (prompt.clone(), self.matches(header, rows, cx).into_any_element(), h_flex().gap_2().child(commit))
            }
            PromptView::Describe { artist, album, preview, .. } => {
                let has = !preview.is_empty();
                let write = Button::new("write").when(!has, |b| b.primary()).label(if has { "Write another" } else { "Write one" }).loading(self.writing).on_click(cx.listener(|panel, _, _, cx| {
                    let context = panel.context.read(cx).value().to_string();
                    panel.answer(PromptAnswer::Generate { context }, cx);
                }));
                let accept = Button::new("accept").primary().label("Use this description").disabled(!has || self.writing).on_click(cx.listener(|panel, _, _, cx| panel.choose(cx)));
                (format!("Description of {album} by {artist}"), self.description(preview, cx).into_any_element(), h_flex().gap_2().child(write).when(has, |h| h.child(accept)))
            }
        };
        let keys = match &prompt {
            PromptView::Pick { .. } => "↑ ↓ to move, Return to choose, Esc to skip",
            PromptView::Describe { preview, .. } if preview.is_empty() => "Esc to go without",
            PromptView::Describe { .. } => "Return to use it, Esc to go without",
        };
        let theme = cx.theme();
        v_flex()
            .id("question")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|panel, _: &Next, _, cx| panel.step(1, cx)))
            .on_action(cx.listener(|panel, _: &Previous, _, cx| panel.step(-1, cx)))
            .on_action(cx.listener(|panel, _: &Choose, _, cx| panel.choose(cx)))
            .on_action(cx.listener(|panel, _: &Skip, _, cx| panel.skip(cx)))
            .flex_none()
            .w_full()
            .gap_3()
            .p_4()
            .border_t_1()
            .border_color(theme.input)
            .bg(theme.popover)
            .child(h_flex().gap_2().child(Icon::new(IconName::CircleQuestionMark).size_4().text_color(theme.warning)).child(div().text_sm().font_semibold().child(SharedString::from(question))))
            .child(body)
            .child(
                h_flex()
                    .justify_between()
                    .child(ui::note(keys, cx))
                    .child(h_flex().gap_2().child(Button::new("skip").label("Skip").on_click(cx.listener(|panel, _, _, cx| panel.skip(cx)))).child(commit)),
            )
            .into_any_element()
    }
}

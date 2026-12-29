//! Every job since the app opened: what it said, how it went, and a way to stop it.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::jobs::{JobSnapshot, JobStatus};

use super::Screen;
use crate::{desk, format, ui};

pub struct ActivityPage {
    /// The job picked from the list; the latest when none has been.
    picked: Option<u64>,
    /// The job on show, with its log.
    job: Option<JobSnapshot>,
    log: UniformListScrollHandle,
    list: ScrollHandle,
    /// Keep the end of the log in view, until the user scrolls up to read.
    following: bool,
    _store: Subscription,
    _clock: Task<()>,
}

impl ActivityPage {
    pub fn new(picked: Option<u64>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        let mut page = Self {
            picked,
            job: None,
            log: UniformListScrollHandle::new(),
            list: ScrollHandle::new(),
            following: true,
            _store: cx.observe(&store, |page, _, cx| page.read(cx)),
            // Elapsed times move on their own.
            _clock: cx.spawn(async |page, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                    let ticked = page.update(cx, |page: &mut Self, cx| {
                        if page.job.as_ref().is_some_and(|j| j.status == JobStatus::Running) {
                            cx.notify();
                        }
                    });
                    if ticked.is_err() {
                        return;
                    }
                }
            }),
        };
        page.read(cx);
        page
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        // Whether the end was in view before there was more to show.
        self.following = self.log.is_scrolled_to_end().unwrap_or(true);
        let id = self.picked.or_else(|| desk::store(cx).read(cx).jobs.first().map(|j| j.id));
        self.job = id.and_then(|id| desk::workbench(cx).jobs.snapshot(id));
        if self.following {
            self.log.scroll_to_bottom();
        }
        cx.notify();
    }

    fn pick(&mut self, id: u64, cx: &mut Context<Self>) {
        self.picked = Some(id);
        self.log = UniformListScrollHandle::new();
        self.read(cx);
    }

    fn jobs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.job.as_ref().map(|j| j.id);
        let jobs = desk::store(cx).read(cx).jobs.clone();
        let theme = cx.theme();
        div()
            .relative()
            .w(rems(19.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .child(v_flex().id("jobs").size_full().p_2().gap_0p5().overflow_y_scroll().track_scroll(&self.list).children(jobs.into_iter().map(|job| {
                let chosen = Some(job.id) == shown;
                let when = match job.status {
                    JobStatus::Running => format!("Running for {}", format::elapsed(&job.started_at, None)),
                    JobStatus::Done => format!("Finished {}", format::ago(job.finished_at.as_deref().unwrap_or(&job.started_at))),
                    JobStatus::Failed => format!("Failed {}", format::ago(job.finished_at.as_deref().unwrap_or(&job.started_at))),
                    JobStatus::Cancelled => "Stopped".into(),
                };
                let id = job.id;
                h_flex()
                    .id(("job", id as usize))
                    .gap_2p5()
                    .px_2()
                    .py_1p5()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(job.title.clone())
                    .when(chosen, |r| r.bg(theme.list_active))
                    .when(!chosen, |r| r.hover(|s| s.bg(theme.list_hover)))
                    .on_click(cx.listener(move |page, _, _, cx| page.pick(id, cx)))
                    .child(mark(job.status, cx))
                    .child(ui::lines(job.title, when, cx))
            })))
            .vertical_scrollbar(&self.list)
    }

    fn detail(&self, job: &JobSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let id = job.id;
        let log = job.log.clone().unwrap_or_default();
        let text = log.join("\n");
        let took = format::elapsed(&job.started_at, job.finished_at.as_deref());
        let state = match job.status {
            JobStatus::Running => format!("Running for {took}"),
            JobStatus::Done => format!("Finished in {took}"),
            JobStatus::Failed => format!("Failed after {took}"),
            JobStatus::Cancelled => format!("Stopped after {took}"),
        };
        let theme = cx.theme();
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .gap_3()
                    .px_5()
                    .py_3()
                    .child(mark(job.status, cx))
                    .child(ui::lines(job.title.clone(), state, cx))
                    .when(!log.is_empty(), |h| {
                        h.child(ui::icon_button("copy-log", IconName::Copy, "Copy the log").on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))))
                    })
                    .when(job.status == JobStatus::Running, |h| {
                        h.child(Button::new("stop").small().label("Stop").on_click(move |_, _, cx| desk::store(cx).clone().update(cx, |store, cx| store.stop(id, cx))))
                    }),
            )
            .when_some(job.progress.filter(|(_, total)| *total > 0), |v, (done, total)| {
                v.child(
                    h_flex()
                        .gap_3()
                        .px_5()
                        .pb_3()
                        .child(Progress::new("progress").flex_1().value(done as f32 / total as f32 * 100.))
                        .child(ui::note(format!("{} of {}", format::count(done as i64), format::count(total as i64)), cx).flex_none()),
                )
            })
            .when_some(job.error.clone(), |v, error| {
                v.child(div().mx_5().mb_3().px_3().py_2().rounded(theme.radius).border_1().border_color(theme.danger.opacity(0.4)).bg(theme.danger.opacity(0.08)).text_sm().child(SharedString::from(error)))
            })
            .child(self.lines(log, cx))
    }

    fn lines(&self, log: Vec<String>, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let count = log.len();
        let widest = log.iter().enumerate().max_by_key(|(_, l)| l.chars().count()).map(|(i, _)| i);
        let quiet = count == 0;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .font_family(theme.mono_font_family.clone())
            .text_size(theme.mono_font_size)
            .when(quiet, |d| d.child(ui::note("Nothing logged yet", cx).p_5()))
            .when(!quiet, |d| {
                d.child(
                    uniform_list("log", count, move |range: Range<usize>, _, cx| {
                        range.map(|i| div().px_5().whitespace_nowrap().line_height(rems(1.25)).text_color(tone(&log[i], cx)).child(SharedString::from(log[i].clone()))).collect::<Vec<_>>()
                    })
                    .with_width_from_item(widest)
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .size_full()
                    .py_3()
                    .track_scroll(&self.log),
                )
            })
            .vertical_scrollbar(&self.log)
    }
}

/// Lines are marked by the scrapper itself: `✗` went wrong, `✓` was done, `–` was passed over.
fn tone(line: &str, cx: &App) -> Hsla {
    let theme = cx.theme();
    match line.trim_start().chars().next() {
        Some('✗') => theme.danger,
        Some('–' | '$' | '·') => theme.muted_foreground,
        _ => theme.foreground,
    }
}

/// How a job stands, at a glance.
pub fn mark(status: JobStatus, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (icon, colour) = match status {
        JobStatus::Running => return Spinner::new().small().into_any_element(),
        JobStatus::Done => (IconName::Check, theme.success),
        JobStatus::Failed => (IconName::TriangleAlert, theme.danger),
        JobStatus::Cancelled => (IconName::Ban, theme.muted_foreground),
    };
    Icon::new(icon).size_4().flex_none().text_color(colour).into_any_element()
}

impl Screen for ActivityPage {
    fn title(&self, _: &App) -> SharedString {
        "Activity".into()
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read(cx);
    }
}

impl Render for ActivityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.job.clone() {
            None => v_flex().size_full().justify_center().child(ui::empty(
                IconName::Activity,
                "Nothing has run yet",
                "Whatever you start, here or on another screen, is listed with its log until the app closes.",
                cx,
            )),
            Some(job) => h_flex().size_full().items_stretch().child(self.jobs(cx)).child(self.detail(&job, cx)),
        }
    }
}

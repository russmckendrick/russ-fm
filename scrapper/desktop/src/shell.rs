//! The window: the sidebar, the toolbar, where you have been, and the strip that follows jobs.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::sidebar::{Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, TitleBar, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::jobs::{JobSnapshot, JobStatus};

use crate::finder::Finder;
use crate::format::count;
use crate::pages::activity::ActivityPage;
use crate::pages::arrivals::{AddRelease, ArrivalsPage};
use crate::pages::artist::ArtistPage;
use crate::pages::artists::ArtistsPage;
use crate::pages::assets::AssetsPage;
use crate::pages::boxsets::BoxsetsPage;
use crate::pages::commands::CommandsPage;
use crate::pages::database::DatabasePage;
use crate::pages::gaps::GapsPage;
use crate::pages::overview::OverviewPage;
use crate::pages::record::RecordPage;
use crate::pages::records::{Filter, RecordsPage};
use crate::pages::services::ServicesPage;
use crate::pages::{AnyScreen, Tab};
use crate::question::QuestionPanel;
use crate::store::Changed;
use crate::{desk, look, ui};

/// As tall as the traffic lights need to sit level with the toolbar's buttons.
const BAR: Pixels = px(50.);
/// Places to go back to.
const REMEMBERED: usize = 40;

/// Somewhere to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Overview,
    Records(Filter),
    Record { slug: SharedString, tab: Tab },
    Artists,
    Artist { slug: SharedString, tab: Tab },
    Boxsets,
    Arrivals,
    /// One of the checks, or the first with something to do.
    Gaps(Option<SharedString>),
    /// One job, or the latest.
    Activity(Option<u64>),
    /// One command, by its words.
    Commands(Option<SharedString>),
    Assets,
    Database,
    Services,
}

/// The sidebar's entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    Overview,
    Records,
    Artists,
    Boxsets,
    Arrivals,
    Gaps,
    Activity,
    Commands,
    Assets,
    Database,
    Services,
}

impl Route {
    pub fn record(slug: &str) -> Self {
        Self::Record { slug: slug.to_string().into(), tab: Tab::Overview }
    }

    pub fn artist(slug: &str) -> Self {
        Self::Artist { slug: slug.to_string().into(), tab: Tab::Overview }
    }

    fn place(&self) -> Place {
        match self {
            Self::Overview => Place::Overview,
            Self::Records(_) | Self::Record { .. } => Place::Records,
            Self::Artists | Self::Artist { .. } => Place::Artists,
            Self::Boxsets => Place::Boxsets,
            Self::Arrivals => Place::Arrivals,
            Self::Gaps(_) => Place::Gaps,
            Self::Activity(_) => Place::Activity,
            Self::Commands(_) => Place::Commands,
            Self::Assets => Place::Assets,
            Self::Database => Place::Database,
            Self::Services => Place::Services,
        }
    }

    /// A place as the sidebar opens it, which comes back as it was left.
    fn is_plain(&self) -> bool {
        *self == self.place().route()
    }
}

impl Place {
    /// The sidebar, top to bottom.
    pub const GROUPS: [(&'static str, &'static [Self]); 3] = [
        ("Collection", &[Self::Overview, Self::Records, Self::Artists, Self::Boxsets]),
        ("Upkeep", &[Self::Arrivals, Self::Gaps, Self::Activity]),
        ("Tools", &[Self::Commands, Self::Assets, Self::Database, Self::Services]),
    ];

    pub fn route(self) -> Route {
        match self {
            Self::Overview => Route::Overview,
            Self::Records => Route::Records(Filter::default()),
            Self::Artists => Route::Artists,
            Self::Boxsets => Route::Boxsets,
            Self::Arrivals => Route::Arrivals,
            Self::Gaps => Route::Gaps(None),
            Self::Activity => Route::Activity(None),
            Self::Commands => Route::Commands(None),
            Self::Assets => Route::Assets,
            Self::Database => Route::Database,
            Self::Services => Route::Services,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Records => "Records",
            Self::Artists => "Artists",
            Self::Boxsets => "Box sets",
            Self::Arrivals => "Arrivals",
            Self::Gaps => "Gaps",
            Self::Activity => "Activity",
            Self::Commands => "Commands",
            Self::Assets => "Site assets",
            Self::Database => "Database",
            Self::Services => "Services",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Overview => IconName::House,
            Self::Records => IconName::Disc3,
            Self::Artists => IconName::MicVocal,
            Self::Boxsets => IconName::Package,
            Self::Arrivals => IconName::Inbox,
            Self::Gaps => IconName::ListChecks,
            Self::Activity => IconName::Activity,
            Self::Commands => IconName::SquareTerminal,
            Self::Assets => IconName::Images,
            Self::Database => IconName::Database,
            Self::Services => IconName::PlugZap,
        }
    }
}

/// A screen that has been opened, and what it had read when it was last looked at.
struct Visit {
    route: Route,
    screen: Box<dyn AnyScreen>,
    seen: Cell<u64>,
}

pub struct Shell {
    visits: Vec<Rc<Visit>>,
    at: usize,
    kept: HashMap<Place, Rc<Visit>>,
    /// Goes up whenever something may have changed on disk or in the database.
    revision: u64,
    question: Entity<QuestionPanel>,
    collapsed: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// The one window, for code that isn't inside it.
struct Main {
    window: AnyWindowHandle,
    shell: WeakEntity<Shell>,
}

impl Global for Main {}

fn window_options(cx: &App) -> WindowOptions {
    let mut options = TitleBar::window_options();
    options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(840.)), cx)));
    options.window_min_size = Some(size(px(920.), px(600.)));
    if let Some(titlebar) = &mut options.titlebar {
        titlebar.title = Some("Scrapper".into());
        titlebar.traffic_light_position = Some(point(px(18.), px(18.)));
    }
    options
}

pub fn open(cx: &mut App) {
    let opened = gpui_kit::open_window(window_options(cx), cx, |window, cx| cx.new(|cx| Shell::new(window, cx)));
    cx.spawn(async move |cx| match opened.await {
        Ok((window, shell)) => cx.update(|cx| {
            let _ = window.update(cx, |_, window, cx| {
                window.on_window_should_close(cx, |window, cx| may_leave(window, cx, |window, _| window.remove_window()));
            });
            cx.set_global(Main { window, shell: shell.downgrade() });
        }),
        Err(e) => {
            eprintln!("scrapper-desktop: could not open a window: {e:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// There is no collection to show: say so in a window, as the terminal may not be there to.
pub fn open_failure(message: String, cx: &mut App) {
    struct Failure(SharedString);
    impl Render for Failure {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let advice = format!("{}. Run scrapper/install.sh once, or start this with --config.", self.0);
            v_flex()
                .size_full()
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .child(TitleBar::new())
                .child(ui::empty(IconName::TriangleAlert, "Couldn’t open the collection", advice, cx).flex_1())
        }
    }
    cx.on_action(|_: &crate::Quit, cx| cx.quit());
    gpui_kit::open_window(window_options(cx), cx, |_, cx| cx.new(|_| Failure(message.into()))).detach_and_log_err(cx);
}

/// Go somewhere, from anywhere.
pub fn go(route: Route, window: &mut Window, cx: &mut App) {
    with_shell(window, cx, move |shell, window, cx| shell.go(route, window, cx));
}

/// The screen now showing has become another place: a record whose folder was renamed.
pub fn replace(route: Route, window: &mut Window, cx: &mut App) {
    with_shell(window, cx, move |shell, window, cx| {
        shell.visits.truncate(shell.at + 1);
        shell.visits.pop();
        shell.at = shell.visits.len().saturating_sub(1);
        shell.go(route, window, cx);
    });
}

/// Something was saved: have every screen read again when it is next looked at.
pub fn changed(window: &mut Window, cx: &mut App) {
    let store = desk::store(cx).clone();
    store.update(cx, |store, cx| store.reload(cx));
    with_shell(window, cx, |shell, window, cx| shell.outdated(window, cx));
}

fn with_shell(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static) {
    // A screen may be asking while the shell or that screen is being updated.
    window.defer(cx, move |window, cx| {
        if let Some(shell) = cx.try_global::<Main>().and_then(|main| main.shell.upgrade()) {
            shell.update(cx, |shell, cx| f(shell, window, cx));
        }
    });
}

pub fn quit(cx: &mut App) {
    cx.defer(|cx| {
        let Some(window) = cx.try_global::<Main>().map(|main| main.window) else { return cx.quit() };
        let left = window.update(cx, |_, window, cx| may_leave(window, cx, |_, cx| cx.quit()));
        if left.unwrap_or(true) {
            cx.quit();
        }
    });
}

/// Whether the window can go now. If not, a question is on screen and its answer goes ahead.
fn may_leave(window: &mut Window, cx: &mut App, go: impl FnOnce(&mut Window, &mut App) + 'static) -> bool {
    let running = desk::store(cx).read(cx).running().count();
    let unsaved = cx.try_global::<Main>().and_then(|m| m.shell.upgrade()).is_some_and(|shell| shell.read(cx).unsaved(cx));
    let (question, detail, leave) = match (unsaved, running) {
        (false, 0) => return true,
        (true, _) => ("Quit without saving your changes?", "Edits to a record haven’t been saved.", "Discard and Quit"),
        (_, 1) => ("Stop the running job and quit?", "It can be started again; what it has saved is kept.", "Stop and Quit"),
        _ => ("Stop the running jobs and quit?", "They can be started again; what they have saved is kept.", "Stop and Quit"),
    };
    let answer = window.prompt(PromptLevel::Warning, question, Some(detail), &[leave, "Cancel"], cx);
    window
        .spawn(cx, async move |cx| {
            if answer.await == Ok(0) {
                let _ = cx.update(go);
            }
        })
        .detach();
    false
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let first = Self::visit(Route::Overview, 0, window, cx);
        Self {
            kept: HashMap::from([(Place::Overview, first.clone())]),
            visits: vec![first],
            at: 0,
            revision: 0,
            question: cx.new(|cx| QuestionPanel::new(window, cx)),
            collapsed: false,
            focus,
            _subscriptions: vec![
                cx.observe(&store, |_, _, cx| cx.notify()),
                cx.subscribe_in(&store, window, |shell, _, event: &Changed, window, cx| match event {
                    Changed::Finished(job) => shell.finished(job.as_ref().clone(), window, cx),
                    Changed::Library => shell.outdated(window, cx),
                }),
                cx.observe_window_activation(window, |_, window, cx| {
                    if window.is_window_active() {
                        // The command line may have been busy meanwhile.
                        desk::store(cx).clone().update(cx, |store, cx| store.reload(cx));
                    }
                }),
                window.observe_window_appearance(|_, cx| look::apply(cx)),
            ],
        }
    }

    fn here(&self) -> &Rc<Visit> {
        &self.visits[self.at]
    }

    fn unsaved(&self, cx: &App) -> bool {
        self.visits.iter().any(|v| v.screen.unsaved(cx))
    }

    fn visit(route: Route, revision: u64, window: &mut Window, cx: &mut Context<Self>) -> Rc<Visit> {
        let screen: Box<dyn AnyScreen> = match &route {
            Route::Overview => Box::new(cx.new(|cx| OverviewPage::new(window, cx))),
            Route::Records(filter) => Box::new(cx.new(|cx| RecordsPage::new(filter.clone(), window, cx))),
            Route::Record { slug, tab } => Box::new(cx.new(|cx| RecordPage::new(slug.clone(), *tab, window, cx))),
            Route::Artists => Box::new(cx.new(|cx| ArtistsPage::new(window, cx))),
            Route::Artist { slug, tab } => Box::new(cx.new(|cx| ArtistPage::new(slug.clone(), *tab, window, cx))),
            Route::Boxsets => Box::new(cx.new(|cx| BoxsetsPage::new(window, cx))),
            Route::Arrivals => Box::new(cx.new(|cx| ArrivalsPage::new(window, cx))),
            Route::Gaps(check) => Box::new(cx.new(|cx| GapsPage::new(check.clone(), window, cx))),
            Route::Activity(job) => Box::new(cx.new(|cx| ActivityPage::new(*job, window, cx))),
            Route::Commands(command) => Box::new(cx.new(|cx| CommandsPage::new(command.clone(), window, cx))),
            Route::Assets => Box::new(cx.new(|cx| AssetsPage::new(window, cx))),
            Route::Database => Box::new(cx.new(|cx| DatabasePage::new(window, cx))),
            Route::Services => Box::new(cx.new(|cx| ServicesPage::new(window, cx))),
        };
        Rc::new(Visit { route, screen, seen: Cell::new(revision) })
    }

    fn go(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if self.visits.get(self.at).is_some_and(|v| v.route == route) {
            return;
        }
        let place = route.place();
        let visit = match self.kept.get(&place).filter(|_| route.is_plain()) {
            Some(kept) => kept.clone(),
            None => {
                let visit = Self::visit(route, self.revision, window, cx);
                if visit.route.is_plain() {
                    self.kept.insert(place, visit.clone());
                }
                visit
            }
        };
        self.visits.truncate(self.at + 1);
        self.visits.push(visit);
        if self.visits.len() > REMEMBERED {
            self.visits.remove(0);
        }
        self.arrive(self.visits.len() - 1, window, cx);
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.at.checked_add_signed(by).filter(|at| *at < self.visits.len()) {
            self.arrive(at, window, cx);
        }
    }

    fn arrive(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.at = at;
        self.catch_up(window, cx);
        window.set_window_title(&self.here().screen.title(cx));
        // What had the focus may have gone with the last screen.
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn outdated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revision += 1;
        self.catch_up(window, cx);
        cx.notify();
    }

    fn catch_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here().clone();
        if here.seen.replace(self.revision) != self.revision {
            here.screen.refresh(window, cx);
        }
    }

    fn finished(&mut self, job: JobSnapshot, window: &mut Window, cx: &mut Context<Self>) {
        desk::artwork(cx).clone().update(cx, |artwork, cx| artwork.look_again(cx));
        self.outdated(window, cx);
        let id = job.id;
        // Its own page shows how it ended.
        let watching = matches!(self.here().route, Route::Activity(_));
        let note = match job.status {
            JobStatus::Done if !watching => Notification::success(job.title).title("Finished"),
            JobStatus::Failed if !watching => {
                let why = job.error.unwrap_or_else(|| "No reason was given".into());
                Notification::error(format!("{}: {why}", job.title)).title("That didn’t finish").autohide(false)
            }
            _ => return,
        };
        // Someone who is elsewhere should find it when they come back.
        let note = if window.is_window_active() { note } else { note.autohide(false) };
        window.push_notification(note.on_click(move |_, window, cx| go(Route::Activity(Some(id)), window, cx)), cx);
    }

    // --- what is drawn ------------------------------------------------------

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let here = self.here().route.place();
        let store = desk::store(cx).read(cx);
        let (records, artists) = store.library.as_ref().map(|l| (l.items.len(), l.artists.len())).unwrap_or_default();
        let gaps = store.gaps.as_ref().map_or(0, |g| g.iter().filter(|c| c.count > 0).count());
        let running = store.running().count();
        let entry = |place: &Place| {
            let place = *place;
            let busy = place == Place::Activity && running > 0;
            let tally = match place {
                Place::Records => records,
                Place::Artists => artists,
                Place::Gaps => gaps,
                _ => 0,
            };
            SidebarMenuItem::new(place.label())
                .id(place.label())
                .icon(Icon::new(place.icon()))
                .active(place == here)
                .on_click(move |_, window, cx| go(place.route(), window, cx))
                .when(tally > 0 || busy, |item| {
                    item.suffix(move |_, cx| {
                        let quiet = cx.theme().muted_foreground;
                        h_flex().when(busy, |s| s.child(Spinner::new().xsmall())).when(!busy, |s| s.child(div().text_xs().text_color(quiet).child(count(tally as i64))))
                    })
                })
        };
        let groups = Place::GROUPS.map(|(label, places)| SidebarGroup::new(label).child(SidebarMenu::new().gap_0p5().pb_3().children(places.iter().map(entry).collect::<Vec<_>>())));
        Sidebar::new("sidebar").collapsible(false).w(rems(14.)).border_0().children(groups)
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.here().screen.title(cx);
        let border = cx.theme().title_bar_border;
        let step = |id: &'static str, icon, says: &'static str, by: isize, can: bool, cx: &mut Context<Self>| {
            ui::icon_button(id, icon, says).disabled(!can).on_click(cx.listener(move |shell, _, window, cx| shell.step(by, window, cx)))
        };
        TitleBar::new().h(BAR).bg(cx.theme().background).border_color(border).when(!self.collapsed, |bar| bar.pl_4()).when(self.collapsed, |bar| bar.pl(px(88.))).child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .pr_4()
                .child(step("back", IconName::ChevronLeft, "Back", -1, self.at > 0, cx))
                .child(step("forward", IconName::ChevronRight, "Forward", 1, self.at + 1 < self.visits.len(), cx))
                .child(div().ml_2().flex_1().min_w_0().truncate().font_semibold().child(title))
                .child(
                    Button::new("open-anything")
                        .outline()
                        .small()
                        .w(rems(15.))
                        .accessibility_label("Search records, artists and commands")
                        .on_click(|_, window, cx| Finder::open(window, cx))
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .text_color(cx.theme().muted_foreground)
                                .child(Icon::new(IconName::Search).size_3p5())
                                .child(div().flex_1().text_left().child("Search everything"))
                                .child(Kbd::new(Keystroke::parse("cmd-k").expect("a key")).appearance(false)),
                        ),
                ),
        )
    }

    /// What is running now, whatever screen is showing.
    fn strip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let store = desk::store(cx).read(cx);
        let job = store.running().next()?;
        let (id, asking, others) = (job.id, job.prompt.is_some(), store.running().count() - 1);
        let said = if asking { "Waiting for your answer".into() } else { store.last_said(id).unwrap_or_else(|| "Starting…".into()) };
        let title = if others > 0 { format!("{} and {others} more", job.title) } else { job.title.clone() };
        let theme = cx.theme();
        Some(
            h_flex()
                .id("job-strip")
                .flex_none()
                .w_full()
                .gap_3()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(theme.status_bar_border)
                .bg(theme.status_bar)
                .child(if asking { Icon::new(IconName::CircleQuestionMark).size_4().text_color(theme.warning).into_any_element() } else { Spinner::new().small().into_any_element() })
                .child(ui::lines(title, said, cx))
                .when_some(job.progress.filter(|(_, total)| *total > 0), |strip, (done, total)| {
                    strip
                        .child(Progress::new("job-progress").w(rems(9.)).value(done as f32 / total as f32 * 100.))
                        .child(ui::note(format!("{} of {}", count(done as i64), count(total as i64)), cx).flex_none())
                })
                .child(Button::new("show-job").ghost().small().label("Show log").on_click(move |_, window, cx| go(Route::Activity(Some(id)), window, cx)))
                .child(Button::new("stop-job").small().label("Stop").on_click(move |_, _, cx| desk::store(cx).clone().update(cx, |store, cx| store.stop(id, cx)))),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        macro_rules! place {
            ($action:ty, $place:expr) => {
                |_: &$action, window: &mut Window, cx: &mut App| go($place.route(), window, cx)
            };
        }
        let (ground, ink) = (cx.theme().background, cx.theme().foreground);
        let (side, side_border) = (cx.theme().sidebar, cx.theme().sidebar_border);
        h_flex()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .size_full()
            .items_stretch()
            .bg(ground)
            .text_color(ink)
            .text_sm()
            .on_action(place!(crate::Overview, Place::Overview))
            .on_action(place!(crate::Records, Place::Records))
            .on_action(place!(crate::Artists, Place::Artists))
            .on_action(place!(crate::Boxsets, Place::Boxsets))
            .on_action(place!(crate::Arrivals, Place::Arrivals))
            .on_action(place!(crate::Gaps, Place::Gaps))
            .on_action(place!(crate::Activity, Place::Activity))
            .on_action(place!(crate::Commands, Place::Commands))
            .on_action(place!(crate::SiteAssets, Place::Assets))
            .on_action(place!(crate::Database, Place::Database))
            .on_action(place!(crate::Services, Place::Services))
            .on_action(|_: &crate::AddRelease, window, cx| AddRelease::open(window, cx))
            .on_action(|_: &crate::OpenAnything, window, cx| Finder::open(window, cx))
            .on_action(|_: &crate::Minimise, window, _| window.minimize_window())
            .on_action(|_: &crate::Zoom, window, _| window.zoom_window())
            .on_action(|_: &crate::Close, window, cx| {
                if may_leave(window, cx, |window, _| window.remove_window()) {
                    window.remove_window();
                }
            })
            .on_action(cx.listener(|shell, _: &crate::Back, window, cx| shell.step(-1, window, cx)))
            .on_action(cx.listener(|shell, _: &crate::Forward, window, cx| shell.step(1, window, cx)))
            .on_action(cx.listener(|_, _: &crate::Reload, window, cx| changed(window, cx)))
            .on_action(cx.listener(|shell, _: &crate::Find, window, cx| {
                if !shell.here().screen.find(window, cx) {
                    Finder::open(window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &crate::ToggleSidebar, _, cx| {
                shell.collapsed = !shell.collapsed;
                cx.notify();
            }))
            .when(!self.collapsed, |this| {
                this.child(
                    v_flex()
                        .id("sidebar-column")
                        .flex_none()
                        .h_full()
                        .bg(side)
                        .border_r_1()
                        .border_color(side_border)
                        .child(TitleBar::new().h(BAR).border_0().bg(side))
                        .child(div().flex_1().min_h_0().child(self.sidebar(cx))),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.toolbar(cx))
                    .child(div().flex_1().min_h_0().child(self.here().screen.view()))
                    .child(self.question.clone())
                    .children(self.strip(cx)),
            )
    }
}

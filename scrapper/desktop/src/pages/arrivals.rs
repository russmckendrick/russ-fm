//! What is new in the Discogs collection, and bringing it in: picked from the list, by its ID,
//! or the lot. Artists waiting for their first details are here too.

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::ops::collection::{CandidateState, ClassifiedCandidate, ExistingRelease};
use scrapper::workbench::actions::Process;

use super::records::{choices, Choice, Choices};
use super::Screen;
use crate::format::{self, plural};
use crate::shelf::discogs_url;
use crate::shell::{self, Route};
use crate::ui::{self, Loaded};
use crate::{desk, store::Changed};

pub struct ArrivalsPage {
    found: Loaded<Vec<ClassifiedCandidate>>,
    checked_at: Option<String>,
    checking: bool,
    picked: HashSet<String>,
    unmatched_open: bool,
    newest: Entity<InputState>,
    artists: Entity<InputState>,
    artist: Entity<InputState>,
    biography: bool,
    audiodb: bool,
    scroll: ScrollHandle,
    side: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// A whole number typed into a small field.
fn number(state: &Entity<InputState>, cx: &App) -> usize {
    state.read(cx).value().trim().parse().unwrap_or(1).max(1)
}

impl ArrivalsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |value: &'static str, says: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(says));
        let store = desk::store(cx).clone();
        let artist = field("", "Talk Talk", window, cx);
        let mut page = Self {
            _subscriptions: vec![
                cx.observe(&store, |_, _, cx| cx.notify()),
                // Bringing records in changes what is new. Nothing else does, and asking is slow.
                cx.subscribe(&store, |page, _, event: &Changed, cx| {
                    if matches!(event, Changed::Finished(job) if matches!(job.kind.as_str(), "collection" | "release")) {
                        page.check(cx);
                    }
                }),
                cx.subscribe_in(&artist, window, |page: &mut Self, _, event: &InputEvent, window, cx| {
                    cx.notify();
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        page.enrich_one(window, cx);
                    }
                }),
            ],
            found: Loaded::Loading,
            checked_at: None,
            checking: false,
            picked: HashSet::new(),
            unmatched_open: false,
            newest: field("5", "5", window, cx),
            artists: field("10", "10", window, cx),
            artist,
            biography: false,
            audiodb: false,
            scroll: ScrollHandle::new(),
            side: ScrollHandle::new(),
        };
        page.check(cx);
        page
    }

    /// Ask Discogs.
    fn check(&mut self, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.notify();
        let found = desk::call(cx, |wb| async move { wb.new_in_collection().await });
        cx.spawn(async move |page, cx| {
            let found = found.await;
            let _ = page.update(cx, |page, cx| {
                page.checking = false;
                page.checked_at = Some(chrono::Local::now().to_rfc3339());
                if let Ok(found) = &found {
                    page.picked.retain(|id| found.iter().any(|c| c.candidate.release_id == *id));
                }
                page.found = found.into();
                cx.notify();
            });
        })
        .detach();
    }

    fn enrich_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.artist.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let mut args = vec!["artist".to_string(), name, "--save".into(), "--interactive".into()];
        args.extend(self.biography.then(|| "--perplexity".to_string()));
        args.extend(self.audiodb.then(|| "--theaudiodb".to_string()));
        desk::run(args, window, cx);
    }

    fn pick(&mut self, ids: impl IntoIterator<Item = String>, on: bool, cx: &mut Context<Self>) {
        for id in ids {
            if on { self.picked.insert(id) } else { self.picked.remove(&id) };
        }
        cx.notify();
    }

    fn candidate(&self, first: bool, c: &ClassifiedCandidate, cx: &mut Context<Self>) -> Div {
        let id = c.candidate.release_id.clone();
        let about = [Some(c.candidate.artist.clone()), Some(c.candidate.format.clone()), c.candidate.year.map(|y| y.to_string())];
        let about = about.into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        ui::row(first, cx)
            .child(
                Checkbox::new(SharedString::from(format!("pick-{id}")))
                    .checked(self.picked.contains(&id))
                    .accessibility_label(format!("Bring in {}", c.candidate.title))
                    .on_change(cx.listener({
                        let id = id.clone();
                        move |page, on: &bool, _, cx| page.pick([id.clone()], *on, cx)
                    })),
            )
            .child(ui::lines(c.candidate.title.clone(), about, cx))
            .child(ui::note(format::date_or_dash(c.candidate.date_added.as_deref()), cx).flex_none())
            .when_some(c.slug.clone().filter(|_| c.state == CandidateState::Unmatched), |r, slug| {
                r.child(Button::new(SharedString::from(format!("open-{id}"))).small().label("Open").on_click(move |_, window, cx| shell::go(Route::record(&slug), window, cx)))
            })
            .child(ui::external(SharedString::from(format!("discogs-{id}")), id.clone(), discogs_url(&id)))
    }

    /// One that is here already under another Discogs ID, and what it might replace.
    fn duplicate(&self, first: bool, c: &ClassifiedCandidate, cx: &mut Context<Self>) -> Div {
        let same_day = |e: &ExistingRelease| matches!((&e.date_added, &c.candidate.date_added), (Some(a), Some(b)) if a.get(..10) == b.get(..10));
        v_flex().child(self.candidate(first, c, cx)).child(v_flex().pb_2().pl(rems(2.4)).pr_3().gap_1().children(c.existing.iter().enumerate().map(|(i, e)| {
            let likely = i == 0 && (same_day(e) || c.existing.len() == 1);
            let (slug, old, item) = (e.slug.clone(), e.discogs_id.clone(), c.candidate.clone());
            let gone = e.slug.clone();
            h_flex()
                .gap_3()
                .px_3()
                .py_1p5()
                .rounded(cx.theme().radius)
                .bg(cx.theme().muted.opacity(0.6))
                .child(ui::lines(
                    format!("{} by {}", e.title, e.artists.join(", ")),
                    format!("{}, held as {}, added {}", if likely { "Probably the same record" } else { "Perhaps another pressing" }, e.discogs_id, format::date_or_dash(e.date_added.as_deref())),
                    cx,
                ))
                .child(Button::new(SharedString::from(format!("see-{}", e.discogs_id))).small().label("Open").on_click(move |_, window, cx| shell::go(Route::record(&slug), window, cx)))
                .child(Button::new(SharedString::from(format!("replace-{}-{}", e.discogs_id, item.release_id))).small().label("Replace it…").on_click(move |_, window, cx| {
                    let (old, item) = (old.clone(), item.clone());
                    let detail = format!(
                        "Discogs release {} is brought in with this record’s description and box set links. Release {old} and public/album/{gone}/ are then deleted. The database is backed up first.",
                        item.release_id
                    );
                    ui::confirm(format!("Replace {} with the one in your collection?", item.title), detail, "Replace", ButtonVariant::Danger, window, cx, move |window, cx| {
                        let (old, item) = (old.clone(), item.clone());
                        desk::start(window, cx, move |wb| wb.replace_release(old, item));
                    });
                }))
        })))
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let found = match &self.found {
            Loaded::Loading => return ui::loading("Asking Discogs", cx).into_any_element(),
            Loaded::Failed(fault) => {
                let page = cx.weak_entity();
                return ui::failed(
                    fault,
                    move |_, cx| {
                        let _ = page.update(cx, |page, cx| page.check(cx));
                    },
                    cx,
                )
                .into_any_element();
            }
            Loaded::Ready(found) if found.is_empty() => return ui::empty(IconName::Inbox, "You’re all caught up", "Everything lately added to your Discogs collection is here and matched.", cx).into_any_element(),
            Loaded::Ready(found) => found,
        };
        let of = |state: CandidateState| found.iter().filter(|c| c.state == state).collect::<Vec<_>>();
        let (new, same, unmatched) = (of(CandidateState::New), of(CandidateState::Duplicate), of(CandidateState::Unmatched));
        let ids: Vec<String> = new.iter().map(|c| c.candidate.release_id.clone()).collect();
        let all = !ids.is_empty() && ids.iter().all(|id| self.picked.contains(id));
        let some = ids.iter().any(|id| self.picked.contains(id));
        v_flex()
            .gap_6()
            .when(!new.is_empty(), |v| {
                v.child(
                    v_flex()
                        .gap_2()
                        .child(h_flex().gap_3().px_3().child(Checkbox::new("pick-all").checked(all).indeterminate(some && !all).accessibility_label("Pick every new record").on_change(cx.listener(move |page, on: &bool, _, cx| page.pick(ids.clone(), *on, cx)))).child(ui::heading(format!("New ({})", new.len()))))
                        .child(ui::panel(cx).children(new.iter().enumerate().map(|(i, c)| self.candidate(i == 0, c, cx)))),
                )
            })
            .when(!same.is_empty(), |v| {
                v.child(
                    ui::section(format!("Here already under another Discogs ID ({})", same.len()))
                        .child(ui::note("Usually a submission that Discogs has since merged into the release now in your collection. Tick one only if it really is a separate record.", cx))
                        .child(ui::panel(cx).children(same.iter().enumerate().map(|(i, c)| self.duplicate(i == 0, c, cx)))),
                )
            })
            .when(!unmatched.is_empty(), |v| {
                let open = self.unmatched_open;
                v.child(
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(ui::heading(format!("Here, but nothing matched ({})", unmatched.len())))
                                .child(Button::new("unmatched").ghost().small().label(if open { "Hide" } else { "Show" }).aria_expanded(open).on_click(cx.listener(|page, _, _, cx| {
                                    page.unmatched_open = !page.unmatched_open;
                                    cx.notify();
                                }))),
                        )
                        .child(ui::note("Brought in before without a match on Apple Music, Spotify or Last.fm. Tick them to try again.", cx))
                        .when(open, |v| v.child(ui::panel(cx).children(unmatched.iter().enumerate().map(|(i, c)| self.candidate(i == 0, c, cx))))),
                )
            })
            .into_any_element()
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<_> = self.found.ready().into_iter().flatten().filter(|c| self.picked.contains(&c.candidate.release_id)).map(|c| c.candidate.clone()).collect();
        let busy = desk::store(cx).read(cx).running().any(|j| j.kind == "collection");
        let newest = self.newest.clone();
        h_flex()
            .flex_none()
            .gap_2()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(ui::note("The newest", cx).text_sm().flex_none())
            .child(Input::new(&self.newest).id("how-many").small().w(rems(3.4)).flex_none().aria_label("How many of the newest"))
            .child(Button::new("bring-newest").flex_none().small().label("Bring in").disabled(busy).on_click(move |_, window, cx| {
                let n = number(&newest, cx);
                desk::start(window, cx, move |wb| wb.process_releases(Process::Newest(n)));
            }))
            .child(div().flex_1())
            .child(
                Button::new("bring-picked")
                    .primary()
                    .label(if items.is_empty() { "Bring in ticked".to_string() } else { format!("Bring in {}", plural(items.len(), "record")) })
                    .disabled(items.is_empty() || busy)
                    .on_click(move |_, window, cx| {
                        let items = items.clone();
                        desk::start(window, cx, move |wb| wb.process_releases(Process::Picked(items)));
                    }),
            )
    }

    fn others(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let artists = self.artists.clone();
        let named = !self.artist.read(cx).value().trim().is_empty();
        v_flex()
            .gap_8()
            .child(
                ui::section("Not in your collection")
                    .child(ui::note("Any Discogs release, by its ID or its page.", cx))
                    .child(h_flex().child(Button::new("add-release").label("Add a release…").on_click(|_, window, cx| AddRelease::open(window, cx)))),
            )
            .child(
                ui::section("Artists")
                    .child(ui::note("Fetch the next few artists that have no details yet.", cx))
                    .child(h_flex().gap_2().child(Input::new(&self.artists).id("how-many-artists").small().w(rems(3.4)).aria_label("How many artists")).child(Button::new("enrich-next").small().label("Fetch artists").on_click(move |_, window, cx| {
                        let n = number(&artists, cx);
                        desk::start(window, cx, move |wb| wb.enrich_artists(n));
                    })))
                    .child(ui::note("Or one of them, by name.", cx).mt_2())
                    .child(Input::new(&self.artist).id("artist-name").small().aria_label("Artist’s name"))
                    .child(Checkbox::new("biography").small().label("Write the biography with Perplexity").checked(self.biography).on_change(cx.listener(|page, on: &bool, _, cx| {
                        page.biography = *on;
                        cx.notify();
                    })))
                    .child(Checkbox::new("audiodb").small().label("Look in TheAudioDB too").checked(self.audiodb).on_change(cx.listener(|page, on: &bool, _, cx| {
                        page.audiodb = *on;
                        cx.notify();
                    })))
                    .child(h_flex().child(Button::new("enrich-one").small().label("Fetch this artist").disabled(!named).on_click(cx.listener(|page, _, window, cx| page.enrich_one(window, cx))))),
            )
            .child(
                ui::section("The whole collection")
                    .child(ui::note("Goes through everything on Discogs without asking, taking the first match, and passes over what is done already.", cx))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("resume").small().label("Resume").on_click(|_, window, cx| desk::run(["collection", "--resume"], window, cx)))
                            .child(Button::new("dry-run").small().label("Try it without saving").on_click(|_, window, cx| desk::run(["collection", "--resume", "--dry-run"], window, cx))),
                    ),
            )
    }
}

impl Screen for ArrivalsPage {
    fn title(&self, _: &App) -> SharedString {
        "Arrivals".into()
    }

    fn refresh(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl Render for ArrivalsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let checked = match &self.checked_at {
            Some(at) if !self.checking => format!("Checked {}", format::ago(at)),
            _ => "Checking".into(),
        };
        h_flex()
            .size_full()
            .items_stretch()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .flex_none()
                            .items_start()
                            .gap_4()
                            .px_6()
                            .pt_3()
                            .child(ui::note(format!("The newest in your Discogs collection that still need bringing in. {checked}."), cx).flex_1().min_w_0())
                            .child(Button::new("check-again").flex_none().small().icon(Icon::new(IconName::RefreshCw)).label("Check again").loading(self.checking).on_click(cx.listener(|page, _, _, cx| page.check(cx)))),
                    )
                    .child(ui::scroller("arrivals", &self.scroll, self.list(cx)))
                    .child(self.bar(cx)),
            )
            .child(v_flex().w(rems(18.)).flex_none().h_full().border_l_1().border_color(cx.theme().border).child(ui::scroller("other-ways", &self.side, self.others(cx))))
    }
}

/// `123456`, `r123456`, `[r123456]` or a page on discogs.com → the release's ID.
pub fn release_id(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>();
    let id = match text.to_ascii_lowercase().split_once("discogs.com/") {
        Some((_, page)) => digits(page.split_once("release/")?.1),
        None => {
            let bare = text.trim_start_matches('[').trim_end_matches(']');
            let bare = bare.strip_prefix(['r', 'R']).unwrap_or(bare);
            if digits(bare).len() != bare.len() {
                return None;
            }
            bare.to_string()
        }
    };
    (!id.is_empty()).then_some(id)
}

/// ⌘N: one release, whether or not it is in the collection.
pub struct AddRelease {
    release: Entity<InputState>,
    boxset: Entity<InputState>,
    cover: Entity<InputState>,
    artwork: SharedString,
    artworks: Choices,
    save: bool,
    ask: bool,
    fresh: bool,
    more: bool,
    _subscriptions: Vec<Subscription>,
}

/// Where the cover can come from, as `scrapper release --prefer` names them.
const ARTWORK: [(&str, &str); 6] = [("", "Whichever is best"), ("apple-music", "Apple Music"), ("spotify", "Spotify"), ("theaudiodb", "TheAudioDB"), ("discogs", "Discogs"), ("v1", "The first version of the site")];

impl AddRelease {
    pub fn open(window: &mut Window, cx: &mut App) {
        if window.has_active_dialog(cx) {
            return;
        }
        let form = cx.new(|cx| {
            let mut field = |says: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(says));
            let (release, boxset, cover) = (field("38794683, or its page on discogs.com"), field("The box’s Discogs ID"), field("https://"));
            let list = SearchableVec::new(ARTWORK.map(|(value, title)| Choice::new(value, title)).to_vec());
            let (artworks, on_artwork) = choices(list, &"".into(), false, window, cx, |form: &mut Self, value, _, cx| {
                form.artwork = value;
                cx.notify();
            });
            let mut subscriptions = vec![on_artwork];
            subscriptions.extend([&release, &boxset, &cover].map(|state| {
                cx.subscribe(state, |_: &mut Self, _, _: &InputEvent, cx| cx.notify())
            }));
            Self { release, boxset, cover, artwork: "".into(), artworks, save: true, ask: true, fresh: false, more: false, _subscriptions: subscriptions }
        });
        let input = form.read(cx).release.focus_handle(cx);
        ui::open_form("Add a release", px(520.), form, input, window, cx);
    }

    fn args(&self, cx: &App) -> Option<Vec<String>> {
        let mut args = vec!["release".to_string(), release_id(&self.release.read(cx).value())?];
        let mut flag = |on: bool, name: &str| args.extend(on.then(|| name.to_string()));
        flag(self.save, "--save");
        flag(self.ask, "--interactive");
        flag(self.fresh, "--force-refresh");
        if !self.artwork.is_empty() {
            args.extend(["--prefer".into(), self.artwork.to_string()]);
        }
        if let Some(id) = release_id(&self.boxset.read(cx).value()) {
            args.extend(["--boxset".into(), id]);
        }
        let cover = self.cover.read(cx).value();
        if !cover.trim().is_empty() {
            args.extend(["--custom-cover".into(), cover.trim().to_string()]);
        }
        Some(args)
    }
}

impl ui::Form for AddRelease {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(args) = self.args(cx) {
            window.close_dialog(cx);
            desk::run(args, window, cx);
        }
    }
}

impl Render for AddRelease {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.args(cx).is_some();
        let wrong = !ready && !self.release.read(cx).value().trim().is_empty();
        let named = |label: &'static str, field: AnyElement| v_flex().gap_1().child(ui::note(label, cx)).child(field);
        v_flex()
            .pt_2()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(Input::new(&self.release).id("release-id").aria_label("Release ID or page"))
                    .when(wrong, |v| v.child(ui::note("That isn’t a Discogs release ID or the address of one.", cx).text_color(cx.theme().danger))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(Checkbox::new("save").label("Save it to the database and the site").checked(self.save).on_change(cx.listener(|form, on: &bool, _, cx| {
                        form.save = *on;
                        cx.notify();
                    })))
                    .child(Checkbox::new("ask").label("Ask me about each match and the description").checked(self.ask).on_change(cx.listener(|form, on: &bool, _, cx| {
                        form.ask = *on;
                        cx.notify();
                    })))
                    .child(Checkbox::new("fresh").label("Fetch everything again if it is here already, and save it").checked(self.fresh).on_change(cx.listener(|form, on: &bool, _, cx| {
                        form.fresh = *on;
                        cx.notify();
                    }))),
            )
            .when(self.more, |v| {
                v.child(named("Artwork from", Select::new(&self.artworks).accessibility_label("Artwork from").into_any_element()))
                    .child(named("One of the albums in this box set", Input::new(&self.boxset).id("box").aria_label("Box set’s Discogs ID").into_any_element()))
                    .child(named("A cover of your own, by address", Input::new(&self.cover).id("cover").aria_label("Cover’s address").into_any_element()))
            })
            .child(
                h_flex()
                    .justify_between()
                    .child(Button::new("more").ghost().small().ml(px(-8.)).label(if self.more { "Fewer options" } else { "More options" }).aria_expanded(self.more).on_click(cx.listener(|form, _, _, cx| {
                        form.more = !form.more;
                        cx.notify();
                    })))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("cancel").label("Cancel").on_click(|_, window, cx| window.close_dialog(cx)))
                            .child(Button::new("go").primary().label(if self.save || self.fresh { "Add release" } else { "Look without saving" }).disabled(!ready).on_click(cx.listener(|form, _, window, cx| ui::Form::submit(form, window, cx)))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn release_ids_are_read_from_what_people_paste() {
        for good in ["38794683", " r38794683 ", "[r38794683]", "https://www.discogs.com/release/38794683-Fudge", "https://www.discogs.com/de/release/38794683", "discogs.com/release/38794683?x=1"] {
            assert_eq!(release_id(good).as_deref(), Some("38794683"), "{good}");
        }
        for bad in ["", "fudge", "r", "https://www.discogs.com/master/1234", "12 34", "https://www.discogs.com/release/"] {
            assert_eq!(release_id(bad), None, "{bad}");
        }
    }
}

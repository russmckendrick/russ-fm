//! ⌘K: go to a record, an artist or a screen, or start something, by typing some of its name.

use std::cmp::Reverse;

use gpui_kit::assets::IconName;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::{h_flex, ActiveTheme as _, IndexPath, Icon, WindowExt as _};
use gpui_kit::*;

use crate::artwork::{self, Picture};
use crate::format::{fold, matches, plural};
use crate::pages::arrivals::AddRelease;
use crate::shell::{self, Place, Route};
use crate::ui::{self, Cover};
use crate::desk;

/// Enough to choose from without scrolling far.
const RECORDS: usize = 12;
const ARTISTS: usize = 6;

type Act = fn(&mut Window, &mut App);

#[derive(Clone)]
enum Hit {
    Go(Route),
    Act(Act),
}

struct Entry {
    label: SharedString,
    detail: SharedString,
    mark: Mark,
    hit: Hit,
}

#[derive(Clone)]
enum Mark {
    Icon(IconName),
    Cover(Picture),
    Face(Picture),
}

pub struct Finder {
    state: Entity<CommandState>,
    groups: Vec<(&'static str, Vec<Entry>)>,
    _artwork: Subscription,
}

fn commands() -> Vec<(&'static str, &'static str, IconName, Act)> {
    vec![
        ("Add a release…", "scrapper release", IconName::Plus, AddRelease::open),
        ("Test the services", "scrapper test", IconName::PlugZap, |window, cx| desk::start(window, cx, |wb| wb.probe_services())),
        ("Rebuild collection.json", "scrapper generate-collection", IconName::Braces, |window, cx| desk::start(window, cx, |wb| wb.generate_collection())),
        ("Resume the whole collection", "scrapper collection --resume", IconName::Play, |window, cx| desk::run(["collection", "--resume"], window, cx)),
        ("Back up the database", "scrapper backup", IconName::DatabaseBackup, |window, cx| desk::run(["backup"], window, cx)),
    ]
}

impl Finder {
    pub fn open(window: &mut Window, cx: &mut App) {
        if window.has_active_dialog(cx) {
            return;
        }
        let state = cx.new(|cx| CommandState::new(window, cx));
        let finder = cx.new(|cx| {
            let mut finder = Finder { state: state.clone(), groups: Vec::new(), _artwork: artwork::follow(cx) };
            finder.search("", cx);
            finder
        });
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                state.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog.close_button(false).p_0().w(px(620.)).child(finder.clone())
        });
    }

    fn search(&mut self, query: &str, cx: &mut Context<Self>) {
        let needle = fold(query.trim());
        self.groups.clear();
        let library = desk::store(cx).read(cx).library.clone().filter(|_| needle.chars().count() >= 2);
        if let Some(library) = library {
            // Names that start with what was typed come first, then the latest in.
            let mut records: Vec<_> =
                library.items.iter().filter(|i| matches(&fold(&format!("{} {} {}", i.title, i.artist, i.discogs_id.as_deref().unwrap_or_default())), &needle)).collect();
            records.sort_by_cached_key(|i| (!fold(&i.title).starts_with(&needle), Reverse(i.date_added.clone())));
            let mut artists: Vec<_> = library.artists.iter().filter(|a| matches(&fold(&a.name), &needle)).collect();
            artists.sort_by_cached_key(|a| (!fold(&a.name).starts_with(&needle), Reverse(a.release_count)));
            self.add(
                "Artists",
                artists
                    .into_iter()
                    .take(ARTISTS)
                    .map(|a| Entry { label: a.name.clone().into(), detail: plural(a.release_count, "record").into(), mark: Mark::Face(Picture::avatar(&a.slug)), hit: Hit::Go(Route::artist(&a.slug)) })
                    .collect(),
            );
            self.add(
                "Records",
                records
                    .into_iter()
                    .take(RECORDS)
                    .map(|i| Entry { label: i.title.clone().into(), detail: i.artist.clone().into(), mark: Mark::Cover(Picture::cover(&i.slug)), hit: Hit::Go(Route::record(&i.slug)) })
                    .collect(),
            );
        }
        let places = Place::GROUPS.iter().flat_map(|(_, places)| *places).filter(|p| matches(&fold(p.label()), &needle));
        self.add("Go to", places.map(|p| Entry { label: p.label().into(), detail: "".into(), mark: Mark::Icon(p.icon()), hit: Hit::Go(p.route()) }).collect());
        self.add(
            "Start",
            commands()
                .into_iter()
                .filter(|(label, detail, ..)| matches(&fold(&format!("{label} {detail}")), &needle))
                .map(|(label, detail, icon, act)| Entry { label: label.into(), detail: detail.into(), mark: Mark::Icon(icon), hit: Hit::Act(act) })
                .collect(),
        );
        cx.notify();
    }

    fn add(&mut self, heading: &'static str, entries: Vec<Entry>) {
        if !entries.is_empty() {
            self.groups.push((heading, entries));
        }
    }

    fn confirm(&mut self, at: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        // Every entry is in a group, and the first section is for those that aren't.
        let Some(hit) = self.groups.get(at.section).and_then(|(_, entries)| entries.get(at.row)).map(|e| e.hit.clone()) else { return };
        window.close_dialog(cx);
        match hit {
            Hit::Go(route) => shell::go(route, window, cx),
            Hit::Act(act) => window.defer(cx, act),
        }
    }
}

impl Render for Finder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (asked, chosen) = (cx.weak_entity(), cx.weak_entity());
        let mut command = Command::new(&self.state)
            .filterable(false)
            .bordered(false)
            .rounded(cx.theme().radius_lg)
            .max_h(rems(24.))
            .placeholder("Search records, artists and commands")
            .on_query(move |query, _, cx| {
                let _ = asked.update(cx, |finder, cx| finder.search(query, cx));
            })
            .on_confirm(move |at, window, cx| {
                let _ = chosen.update(cx, |finder, cx| finder.confirm(at, window, cx));
            })
            .empty(|_, _, cx| ui::empty(IconName::SearchX, "Nothing matches", "", cx));
        for (heading, entries) in &self.groups {
            command = command.group(CommandGroup::new().label(*heading).items(entries.iter().map(|entry| {
                let (label, detail, mark) = (entry.label.clone(), entry.detail.clone(), entry.mark.clone());
                CommandItem::new().label(label.clone()).child(move |_, cx| {
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_3()
                        .child(match mark.clone() {
                            Mark::Icon(icon) => Icon::new(icon).size_4().text_color(cx.theme().muted_foreground).into_any_element(),
                            Mark::Cover(picture) => Cover::new(picture).size_7().into_any_element(),
                            Mark::Face(picture) => Cover::new(picture).round().size_7().into_any_element(),
                        })
                        .child(div().min_w_0().truncate().child(label.clone()))
                        .child(div().flex_1())
                        .child(ui::note(detail.clone(), cx).truncate())
                })
            })));
        }
        command
    }
}

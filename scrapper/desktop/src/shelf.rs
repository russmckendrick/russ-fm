//! Records and artists as covers with a caption, however many fit across.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{v_flex, ActiveTheme as _, ElementExt};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::library::{LibraryArtist, LibraryItem};

use crate::artwork::Picture;
use crate::pages::Tab;
use crate::shell::{self, Route};
use crate::ui::{self, Cover};
use crate::{desk, format};

pub const GAP: Pixels = px(18.);

/// How wide something was last drawn, for laying out what goes in it.
#[derive(Clone, Default)]
pub struct Width(Rc<Cell<Pixels>>);

impl Width {
    /// Measure `element`, drawing `view` again when it has changed.
    pub fn of<E: ElementExt>(&self, element: E, view: EntityId) -> E {
        let width = self.0.clone();
        element.on_prepaint(move |bounds, window, _| {
            if width.replace(bounds.size.width) != bounds.size.width {
                window.on_next_frame(move |_, cx| cx.notify(view));
            }
        })
    }

    /// Covers of at least `smallest` across it: how many, and how wide each comes out.
    pub fn fit(&self, smallest: Pixels, window: &Window) -> (usize, Pixels) {
        let known = self.0.get();
        // Not drawn yet: the window less its sidebar and margins is near enough for one frame.
        let width = if known > px(0.) { known } else { (window.viewport_size().width - px(260.)).max(smallest) };
        fit(width, smallest)
    }
}

fn fit(width: Pixels, smallest: Pixels) -> (usize, Pixels) {
    let columns = (((width + GAP) / (smallest + GAP)).floor() as usize).max(1);
    (columns, (width - GAP * (columns - 1) as f32) / columns as f32)
}

/// How much taller a tile is than it is wide.
pub fn caption_height(window: &Window) -> Pixels {
    window.rem_size() * 2.75
}

fn tile(id: impl Into<ElementId>, width: Pixels, cover: Cover, title: &str, detail: String, cx: &App) -> Stateful<Div> {
    v_flex()
        .id(id)
        .w(width)
        .flex_none()
        .gap_1p5()
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(format!("{title}, {detail}"))
        .tab_index(0)
        .group("tile")
        .child(
            div()
                .rounded_sm()
                .border_2()
                .border_color(transparent_black())
                .m(px(-2.))
                .group_hover("tile", |s| s.border_color(cx.theme().input))
                .child(cover.size(width)),
        )
        .focus_visible(|s| s.bg(cx.theme().list_active).rounded(cx.theme().radius))
        .child(v_flex().child(div().text_sm().truncate().child(SharedString::from(title.to_string()))).child(ui::note(detail, cx).truncate()))
}

/// With who made it, or `about` where that goes without saying.
pub fn record(item: &LibraryItem, about: Option<String>, width: Pixels, cx: &App) -> impl IntoElement + use<> {
    let slug: SharedString = item.slug.clone().into();
    let cover = Cover::new(Picture::cover(&item.slug)).tint(item.color.as_deref());
    let discogs = item.discogs_id.clone();
    tile(slug.clone(), width, cover, &item.title, about.unwrap_or_else(|| item.artist.clone()), cx)
        .on_click({
            let slug = slug.clone();
            move |_, window, cx| shell::go(Route::record(&slug), window, cx)
        })
        .context_menu(move |menu, _, _| record_menu(menu, &slug, discogs.as_deref()))
}

pub fn artist(artist: &LibraryArtist, width: Pixels, cx: &App) -> impl IntoElement + use<> {
    let slug: SharedString = artist.slug.clone().into();
    let cover = Cover::new(Picture::avatar(&artist.slug)).round();
    tile(slug.clone(), width, cover, &artist.name, format::plural(artist.release_count, "record"), cx)
        .on_click({
            let slug = slug.clone();
            move |_, window, cx| shell::go(Route::artist(&slug), window, cx)
        })
        .context_menu(move |menu, _, _| artist_menu(menu, &slug))
}

pub fn record_menu(menu: PopupMenu, slug: &SharedString, discogs: Option<&str>) -> PopupMenu {
    let open = |label: &'static str, tab: Tab| {
        let slug = slug.clone();
        PopupMenuItem::new(label).on_click(move |_, window, cx| shell::go(Route::Record { slug: slug.clone(), tab }, window, cx))
    };
    let folder = slug.clone();
    menu.item(open("Open", Tab::Overview))
        .item(open("Edit", Tab::Edit))
        .item(open("Images", Tab::Images))
        .separator()
        .item(PopupMenuItem::new("Show on russ.fm").on_click({
            let url = format!("{}album/{slug}/", ui::SITE);
            move |_, _, cx| cx.open_url(&url)
        }))
        .when_some(discogs.map(discogs_url), |menu, url| menu.item(PopupMenuItem::new("Show on Discogs").on_click(move |_, _, cx| cx.open_url(&url))))
        .item(PopupMenuItem::new("Show in Finder").on_click(move |_, _, cx| {
            let dir = desk::workbench(cx).cfg.releases_dir().join(folder.as_ref());
            cx.reveal_path(&std::fs::canonicalize(&dir).unwrap_or(dir));
        }))
}

fn artist_menu(menu: PopupMenu, slug: &SharedString) -> PopupMenu {
    let open = |label: &'static str, tab: Tab| {
        let slug = slug.clone();
        PopupMenuItem::new(label).on_click(move |_, window, cx| shell::go(Route::Artist { slug: slug.clone(), tab }, window, cx))
    };
    let folder = slug.clone();
    menu.item(open("Open", Tab::Overview))
        .item(open("Edit", Tab::Edit))
        .item(open("Images", Tab::Images))
        .separator()
        .item(PopupMenuItem::new("Show on russ.fm").on_click({
            let url = format!("{}artist/{slug}/", ui::SITE);
            move |_, _, cx| cx.open_url(&url)
        }))
        .item(PopupMenuItem::new("Show in Finder").on_click(move |_, _, cx| {
            let dir = desk::workbench(cx).cfg.artists_dir().join(folder.as_ref());
            cx.reveal_path(&std::fs::canonicalize(&dir).unwrap_or(dir));
        }))
}

pub fn discogs_url(id: &str) -> String {
    format!("https://www.discogs.com/release/{id}")
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn covers_fill_the_width() {
        let (columns, tile) = fit(px(1000.), px(160.));
        assert_eq!(columns, 5);
        assert!((tile * columns as f32 + GAP * (columns - 1) as f32 - px(1000.)).abs() < px(0.1));
        // Narrower than one cover still shows one.
        assert_eq!(fit(px(80.), px(160.)).0, 1);
    }
}

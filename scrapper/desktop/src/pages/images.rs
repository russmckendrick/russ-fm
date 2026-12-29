//! The pictures of a record or an artist: how large they are, making small ones larger, and
//! which of an artist's the site leads with.

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::actions::SiteScript;
use scrapper::workbench::views::{ImageFile, ImageSet};

use super::editor::save_field;
use super::Kind;
use crate::artwork::{self, Picture};
use crate::ui::{self, Cover, Loaded};
use crate::{desk, shell};

pub struct Images {
    kind: Kind,
    slug: SharedString,
    set: Loaded<ImageSet>,
    /// Being made larger, or put back.
    busy: HashSet<String>,
    choosing: bool,
    scroll: ScrollHandle,
    _artwork: Subscription,
}

/// `fanart02` for `artist-fanart02.jpg`; `None` for the photo.
fn fanart(file: &str) -> Option<&str> {
    let name = file.strip_suffix(".jpg")?.rsplit('-').next()?;
    (name.len() == 8 && name.starts_with("fanart")).then_some(name)
}

impl Images {
    pub fn new(kind: Kind, slug: SharedString, cx: &mut Context<Self>) -> Self {
        let mut images = Self { kind, slug, set: Loaded::Loading, busy: HashSet::new(), choosing: false, scroll: ScrollHandle::new(), _artwork: artwork::follow(cx) };
        images.refresh(cx);
        images
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let (kind, slug) = (self.kind, self.slug.to_string());
        let set = desk::read(cx, move |wb| wb.images(kind.folder(), &slug));
        cx.spawn(async move |images, cx| {
            let set = set.await;
            let _ = images.update(cx, |images, cx| {
                images.set = set.into();
                cx.notify();
            });
        })
        .detach();
    }

    /// Make a picture larger, or put back the one it was made from.
    fn redo(&mut self, path: String, how: Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.busy.insert(path.clone());
        cx.notify();
        let wanted = path.clone();
        let done = desk::read(cx, move |wb| match how {
            Redo::Upscale { force } => wb.upscale_image(&wanted, force).map(drop),
            Redo::Restore => wb.restore_image(&wanted).map(drop),
        });
        cx.spawn_in(window, async move |images, cx| {
            let done = done.await;
            let _ = images.update_in(cx, |images, window, cx| {
                images.busy.remove(&path);
                match done {
                    Ok(()) => {
                        let folder = format!("{}/{}/", images.kind.folder(), images.slug);
                        desk::artwork(cx).clone().update(cx, |artwork, cx| artwork.forget(|p| p.starts_with(&folder), cx));
                        images.refresh(cx);
                    }
                    Err(fault) => desk::complain("Couldn’t change that picture", &fault, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lead with another picture (`hero`), or use one as the artist's photo (`photo`). It is
    /// saved on the artist, and the site's notes on the pictures are made again to match.
    fn choose(&mut self, field: &'static str, choice: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing = true;
        cx.notify();
        let saved = save_field(self.kind, &self.slug, field, choice.to_string(), cx);
        cx.spawn_in(window, async move |images, cx| {
            let saved = saved.await;
            let _ = images.update_in(cx, |images, window, cx| {
                images.choosing = false;
                match saved {
                    Ok(_) => {
                        let slug = images.slug.clone();
                        desk::start(window, cx, move |wb| wb.site_script(SiteScript::ArtistImages, Some(&slug), false));
                        shell::changed(window, cx);
                    }
                    Err(fault) => desk::complain("Couldn’t save that choice", &fault, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn picture(&self, image: &ImageFile, set: &ImageSet, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = |key: &str| set.choices.get(key).and_then(|v| v.as_str()).map(String::from);
        let (hero, photo) = (chosen("hero"), chosen("photo"));
        let busy = self.busy.contains(&image.path);
        let stuck = busy || set.upscaler.is_some();
        let path = image.path.clone();
        let mine = fanart(&image.file).map(String::from);
        let lead = mine.clone().unwrap_or_else(|| "photo".into());
        let wide = image.kind == "fanart";
        let redo = |id: &'static str, how: Redo, cx: &mut Context<Self>| {
            let path = path.clone();
            Button::new((ElementId::from(id), path.clone())).small().on_click(cx.listener(move |images, _, window, cx| images.redo(path.clone(), how, window, cx)))
        };
        let artist = self.kind == Kind::Artist;
        ui::panel(cx)
            .w(rems(if wide { 26. } else { 19. }))
            .child(
                div()
                    .relative()
                    .child(Cover::new(Picture::file(&image.path, 800)).whole().w_full().h(rems(if wide { 14.6 } else { 19. })))
                    .when(busy, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().bg(cx.theme().overlay).child(Spinner::new()))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .child(ui::lines(image.file.clone(), format!("{} by {}", image.width, image.height), cx).flex_none())
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .when(image.hero, |h| h.child(ui::tag(if hero.as_deref() == Some(lead.as_str()) { "Leads the page, chosen" } else { "Leads the page" })))
                            .when(image.photo && artist, |h| h.child(ui::tag(if mine.is_some() && photo == mine { "Artist photo, chosen" } else { "Artist photo" })))
                            .when(image.upscaled, |h| h.child(ui::tag("Made larger"))),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_1p5()
                            .child(match image.target {
                                Some((w, h)) => redo("upscale", Redo::Upscale { force: false }, cx).label(format!("Make it {w} by {h}")).icon(Icon::new(IconName::ImageUpscale)).disabled(stuck),
                                None => redo("upscale", Redo::Upscale { force: true }, cx).label("Double it anyway").tooltip("It is as large as the site needs already").disabled(stuck),
                            })
                            .when(image.upscaled, |h| h.child(redo("restore", Redo::Restore, cx).label("Put the original back").disabled(busy)))
                            .when(artist && hero.as_deref() != Some(lead.as_str()), |h| {
                                let lead = lead.clone();
                                h.child(Button::new((ElementId::from("lead"), image.path.clone())).small().label("Lead with this").disabled(self.choosing).on_click(cx.listener(move |images, _, window, cx| images.choose("hero", &lead, window, cx))))
                            })
                            .when_some(mine.filter(|m| artist && photo.as_ref() != Some(m)), |h, mine| {
                                h.child(Button::new((ElementId::from("photo"), image.path.clone())).small().label("Use as artist photo").disabled(self.choosing).on_click(cx.listener(move |images, _, window, cx| images.choose("photo", &mine, window, cx))))
                            }),
                    ),
            )
    }
}

#[derive(Clone, Copy)]
enum Redo {
    Upscale { force: bool },
    Restore,
}

impl Render for Images {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let set = match &self.set {
            Loaded::Loading => return v_flex().child(ui::loading("Measuring the pictures", cx)),
            Loaded::Failed(fault) => {
                let images = cx.weak_entity();
                return v_flex().child(ui::failed(
                    fault,
                    move |_, cx| {
                        let _ = images.update(cx, |images, cx| images.refresh(cx));
                    },
                    cx,
                ));
            }
            Loaded::Ready(set) if set.images.is_empty() => return v_flex().child(ui::empty(IconName::ImageOff, "No pictures yet", "Fetching this again from its sources will look for some.", cx)),
            Loaded::Ready(set) => set,
        };
        let about = match &set.upscaler {
            Some(why) => format!("Pictures can’t be made larger here: {why}"),
            None => format!("Small pictures can be made larger on this Mac with {}. The original is kept and can be put back.", set.model),
        };
        let choice = |key: &str| set.choices.get(key).and_then(|v| v.as_str()).is_some();
        let automatic = |id: &'static str, label: &'static str, field: &'static str, cx: &mut Context<Self>| {
            Button::new(id).small().label(label).disabled(self.choosing).on_click(cx.listener(move |images, _, window, cx| images.choose(field, "", window, cx)))
        };
        let content = v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .child(ui::note(about, cx).flex_1().min_w_0())
                    .when(choice("hero"), |h| h.child(automatic("auto-hero", "Choose the lead automatically", "hero", cx)))
                    .when(choice("photo"), |h| h.child(automatic("auto-photo", "Use the downloaded photo", "photo", cx))),
            )
            .child(h_flex().flex_wrap().items_start().gap_4().children(set.images.iter().map(|image| self.picture(image, set, cx).into_any_element()).collect::<Vec<_>>()));
        v_flex().size_full().child(ui::scroller("pictures", &self.scroll, content))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn fanart_is_known_by_its_number() {
        assert_eq!(fanart("talk-talk-fanart02.jpg"), Some("fanart02"));
        assert_eq!(fanart("talk-talk-hi-res.jpg"), None);
        assert_eq!(fanart("fanart-hi-res.jpg"), None);
    }
}

//! Covers and photos. GPUI's own cache keeps every image it has drawn, which for a few thousand
//! covers is gigabytes, so this one decodes off the main thread and keeps to a budget.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui_kit::*;
use image::Frame;

use crate::desk::{self, Desk};

/// Decoded pixels to keep: about 250 covers at the grid's size, which is several screens.
const BUDGET: usize = 128 * 1024 * 1024;
/// Images decoding at once.
const AT_ONCE: usize = 6;
/// Requests kept waiting. Scrolling fast asks for hundreds that are gone before their turn.
const WAITING: usize = 96;

/// A picture under the data directory, at least as large as it will be shown.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Picture {
    /// `album/<slug>/<file>` or `artist/<slug>/<file>`; sizes the site doesn't keep are made.
    pub path: SharedString,
    /// Shrink to this on its longer side; the file as it is when it's smaller.
    pub edge: u32,
}

impl Picture {
    /// Album artwork, small enough for a grid.
    pub fn cover(slug: &str) -> Self {
        Self { path: format!("album/{slug}/{slug}-thumb.jpg").into(), edge: 360 }
    }

    pub fn large_cover(slug: &str) -> Self {
        Self { path: format!("album/{slug}/{slug}-medium.jpg").into(), edge: 800 }
    }

    /// The artist's face, square.
    pub fn avatar(slug: &str) -> Self {
        Self { path: format!("artist/{slug}/{slug}-avatar.jpg").into(), edge: 256 }
    }

    pub fn file(path: &str, edge: u32) -> Self {
        Self { path: path.to_string().into(), edge }
    }
}

enum Slot {
    Loading,
    Missing,
    Ready { image: Arc<RenderImage>, bytes: usize, used: u64 },
}

pub enum Shown {
    Loading,
    /// No such file, or not an image.
    Missing,
    Ready(Arc<RenderImage>),
}

#[derive(Default)]
pub struct Artwork {
    slots: HashMap<Picture, Slot>,
    waiting: Vec<Picture>,
    decoding: usize,
    held: usize,
    clock: u64,
}

impl Artwork {
    /// The picture as it is now, sending for it if need be; whoever observes this is told when
    /// it arrives.
    pub fn show(&mut self, picture: &Picture, cx: &mut Context<Self>) -> Shown {
        self.clock += 1;
        match self.slots.get_mut(picture) {
            Some(Slot::Ready { image, used, .. }) => {
                *used = self.clock;
                Shown::Ready(image.clone())
            }
            Some(Slot::Missing) => Shown::Missing,
            Some(Slot::Loading) => Shown::Loading,
            None => {
                self.slots.insert(picture.clone(), Slot::Loading);
                self.waiting.push(picture.clone());
                if self.waiting.len() > WAITING {
                    let dropped = self.waiting.remove(0);
                    self.slots.remove(&dropped);
                }
                self.fetch(cx);
                Shown::Loading
            }
        }
    }

    /// Forget a folder's pictures: a job or an upscale has replaced them.
    pub fn forget(&mut self, matches: impl Fn(&str) -> bool, cx: &mut Context<Self>) {
        let gone: Vec<Picture> = self.slots.iter().filter(|(p, s)| !matches!(s, Slot::Loading) && matches(&p.path)).map(|(p, _)| p.clone()).collect();
        for picture in gone {
            self.discard(&picture, cx);
        }
        cx.notify();
    }

    /// A job has finished: pictures that weren't there may be now.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.slots.retain(|_, slot| !matches!(slot, Slot::Missing));
        cx.notify();
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        while self.decoding < AT_ONCE {
            // The latest asked for is the likeliest to be on screen still.
            let Some(picture) = self.waiting.pop() else { return };
            self.decoding += 1;
            let desk = cx.global::<Desk>();
            let (workbench, wanted) = (desk.workbench.clone(), picture.clone());
            let decoded = desk.runtime.spawn(async move {
                let file = workbench.media.resolve(&wanted.path).await?.context("no such picture")?;
                tokio::task::spawn_blocking(move || decode(&file, wanted.edge)).await?
            });
            cx.spawn(async move |artwork, cx| {
                let decoded = decoded.await.map_err(anyhow::Error::from).and_then(|r| r);
                let _ = artwork.update(cx, |artwork, cx| artwork.arrived(picture, decoded.ok(), cx));
            })
            .detach();
        }
    }

    fn arrived(&mut self, picture: Picture, decoded: Option<(RenderImage, usize)>, cx: &mut Context<Self>) {
        self.decoding -= 1;
        self.clock += 1;
        let slot = match decoded {
            Some((image, bytes)) => {
                self.held += bytes;
                Slot::Ready { image: Arc::new(image), bytes, used: self.clock }
            }
            None => Slot::Missing,
        };
        self.slots.insert(picture, slot);
        while self.held > BUDGET {
            let oldest = self.slots.iter().filter_map(|(p, s)| if let Slot::Ready { used, .. } = s { Some((*used, p)) } else { None }).min_by_key(|(used, _)| *used);
            let Some(picture) = oldest.map(|(_, p)| p.clone()) else { break };
            self.discard(&picture, cx);
        }
        self.fetch(cx);
        cx.notify();
    }

    /// Drop a picture here and from the GPU.
    fn discard(&mut self, picture: &Picture, cx: &mut Context<Self>) {
        if let Some(Slot::Ready { image, bytes, .. }) = self.slots.remove(picture) {
            self.held -= bytes;
            cx.drop_image(image, None);
        }
    }
}

fn decode(file: &std::path::Path, edge: u32) -> Result<(RenderImage, usize)> {
    let mut image = image::ImageReader::open(file)?.with_guessed_format()?.decode()?;
    if image.width().max(image.height()) > edge {
        image = image.resize(edge, edge, image::imageops::FilterType::Triangle);
    }
    let mut pixels = image.into_rgba8();
    // GPUI draws BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let bytes = pixels.len();
    Ok((RenderImage::new(vec![Frame::new(pixels)]), bytes))
}

/// Redraw a screen as its pictures arrive.
pub fn follow<V: 'static>(cx: &mut Context<V>) -> Subscription {
    let artwork = desk::artwork(cx).clone();
    cx.observe(&artwork, |_, _, cx| cx.notify())
}

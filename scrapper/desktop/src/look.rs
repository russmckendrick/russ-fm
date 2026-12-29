//! The Listening Room palette of russ.fm (DESIGN.md): paper by day, the lamp off by night. The
//! records are the only colour; amber marks what is chosen or running, meter red what destroys.
//! This is the one place colours are written down.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

struct Palette {
    ground: Hsla,
    panel: Hsla,
    recessed: Hsla,
    well: Hsla,
    deep: Hsla,
    ink: Hsla,
    muted: Hsla,
    hairline: Hsla,
    strong: Hsla,
    amber: Hsla,
    red: Hsla,
    green: Hsla,
    /// What is written on amber, red and green.
    on_colour: Hsla,
}

impl Palette {
    fn new(night: bool) -> Self {
        let pick = |day: u32, dark: u32| rgb(if night { dark } else { day }).into();
        Self {
            ground: pick(0xf1eee7, 0x1b1a18),
            panel: pick(0xf7f5ee, 0x232120),
            recessed: pick(0xeae6db, 0x161513),
            well: pick(0xe5e0d3, 0x2d2a27),
            deep: pick(0xdcd6c8, 0x383430),
            ink: pick(0x211f1b, 0xeae6dc),
            muted: pick(0x56524a, 0xb3ac9e),
            hairline: pick(0xd9d4c8, 0x34302c),
            strong: pick(0xc3beb0, 0x4b4640),
            amber: pick(0xa86a0e, 0xf2a93b),
            red: pick(0xc04220, 0xe0633f),
            green: pick(0x4c6b3a, 0x9dbb84),
            on_colour: pick(0xf7f5ee, 0x1b1a18),
        }
    }
}

/// Day or night whatever the system says (`--appearance`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Appearance {
    Light,
    Dark,
}

struct Chosen(Appearance);

impl Global for Chosen {}

pub fn choose(appearance: Option<Appearance>, cx: &mut App) {
    if let Some(appearance) = appearance {
        cx.set_global(Chosen(appearance));
    }
    apply(cx);
}

/// Colour the Kit's components to match the system's appearance, and redraw everything.
pub fn apply(cx: &mut App) {
    let night = match cx.try_global::<Chosen>() {
        Some(Chosen(appearance)) => *appearance == Appearance::Dark,
        None => matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
    };
    let p = Palette::new(night);
    // Changing mode loads the Kit's own colours, so it comes first.
    Theme::change(if night { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |theme| {
        // `text_sm` comes out at 13px, the Mac's own size.
        theme.font_size = px(15.);
        theme.mono_font_size = px(12.);
        theme.radius = px(6.);
        theme.radius_lg = px(10.);
        // Over the foot of the sidebar, where it covers nothing that can be pressed.
        theme.notification.placement = Anchor::BottomLeft;
        theme.notification.width = px(320.);
        let clear = p.ground.opacity(0.);
        let c = &mut theme.colors;
        (c.background, c.foreground) = (p.ground, p.ink);
        (c.popover, c.popover_foreground) = (p.panel, p.ink);
        (c.group_box, c.group_box_foreground) = (p.panel, p.ink);
        (c.muted, c.muted_foreground) = (p.well, p.muted);
        (c.border, c.input, c.window_border) = (p.hairline, p.strong, p.hairline);
        (c.caret, c.ring) = (p.amber, p.amber);
        (c.link, c.link_hover, c.link_active) = (p.ink, p.amber, p.amber);
        c.selection = p.amber.opacity(0.28);
        (c.title_bar, c.title_bar_border) = (p.ground, p.hairline);
        (c.status_bar, c.status_bar_border) = (p.recessed, p.hairline);
        (c.sidebar, c.sidebar_foreground, c.sidebar_border) = (p.recessed, p.ink, p.hairline);
        (c.sidebar_accent, c.sidebar_accent_foreground) = (p.deep, p.ink);
        (c.sidebar_primary, c.sidebar_primary_foreground) = (p.ink, p.ground);
        // The one filled button is ink on paper, as the site's keys are.
        let (pressed, held) = (p.ink.opacity(0.86), p.ink.opacity(0.74));
        (c.primary, c.primary_foreground, c.primary_hover, c.primary_active) = (p.ink, p.ground, pressed, held);
        (c.button_primary, c.button_primary_foreground) = (p.ink, p.ground);
        (c.button_primary_hover, c.button_primary_active) = (pressed, held);
        (c.secondary, c.secondary_foreground, c.secondary_hover, c.secondary_active) = (p.well, p.ink, p.deep, p.deep);
        (c.button, c.button_foreground, c.button_hover, c.button_active) = (p.well, p.ink, p.deep, p.deep);
        (c.button_secondary, c.button_secondary_foreground) = (p.well, p.ink);
        (c.button_secondary_hover, c.button_secondary_active) = (p.deep, p.deep);
        let (red_hover, red_held) = (p.red.opacity(0.88), p.red.opacity(0.76));
        (c.danger, c.danger_foreground, c.danger_hover, c.danger_active) = (p.red, p.on_colour, red_hover, red_held);
        (c.button_danger, c.button_danger_foreground) = (p.red, p.on_colour);
        (c.button_danger_hover, c.button_danger_active) = (red_hover, red_held);
        (c.success, c.success_foreground) = (p.green, p.on_colour);
        (c.warning, c.warning_foreground) = (p.amber, p.on_colour);
        (c.info, c.info_foreground) = (p.muted, p.on_colour);
        (c.accent, c.accent_foreground) = (p.well, p.ink);
        (c.list, c.list_hover, c.list_active, c.list_active_border) = (clear, p.well.opacity(0.6), p.deep, p.strong);
        (c.list_even, c.list_head) = (clear, p.recessed);
        (c.table, c.table_hover, c.table_active, c.table_active_border) = (clear, p.well.opacity(0.6), p.deep, p.strong);
        (c.table_even, c.table_head, c.table_head_foreground, c.table_row_border) = (clear, p.ground, p.muted, p.hairline);
        (c.tab, c.tab_bar, c.tab_foreground) = (clear, clear, p.muted);
        (c.tab_active, c.tab_active_foreground, c.tab_bar_segmented) = (p.panel, p.ink, p.well);
        (c.progress_bar, c.slider_bar, c.slider_thumb) = (p.amber, p.amber, p.amber);
        (c.switch, c.switch_thumb) = (p.strong, p.panel);
        (c.skeleton, c.overlay) = (p.well, rgba(0x00000066).into());
        c.scrollbar = clear;
        (c.scrollbar_thumb, c.scrollbar_thumb_hover) = (p.strong.opacity(0.8), p.muted);
    });
    cx.refresh_windows();
}

/// An album's sleeve colour, as published: `#rrggbb`.
pub fn sleeve(hex: &str) -> Option<Hsla> {
    let value = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    (hex.len() == 7).then(|| rgb(value).into())
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn sleeve_colours_are_read_or_left_out() {
        assert_eq!(sleeve("#ff0000"), Some(rgb(0xff0000).into()));
        for odd in ["ff0000", "#f00", "#gg0000", ""] {
            assert_eq!(sleeve(odd), None, "{odd}");
        }
    }
}

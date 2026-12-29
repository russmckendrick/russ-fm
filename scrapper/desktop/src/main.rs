//! Scrapper as a macOS app. Everything it shows and does comes from `scrapper::workbench`,
//! called in process: there is no server behind it.
//!
//! Module map:
//! - [`desk`]: the workbench, the tokio runtime its jobs run on, and how screens read and start.
//! - [`store`]: the library and the jobs, kept current for every screen.
//! - [`artwork`]: covers and photos, decoded off the main thread and kept within a budget.
//! - [`look`]: the Listening Room palette, light and night.
//! - [`shelf`]: records and artists as covers with a caption.
//! - [`shell`]: the window: sidebar, toolbar, history, job strip.
//! - [`question`]: a job's question (pick a match, review a description).
//! - [`finder`]: what ⌘K opens.
//! - [`ui`]: the small pieces screens share.
//! - [`pages`]: one module a screen.

mod artwork;
mod desk;
mod finder;
mod format;
mod look;
mod pages;
mod question;
mod shelf;
mod shell;
mod store;
mod ui;

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use gpui_kit::*;
use scrapper::{workbench::Workbench, Config};

actions!(
    scrapper,
    [
        Activity, AddRelease, Arrivals, Artists, Back, Boxsets, Close, Commands, Database, Find, Forward, Gaps, Hide, HideOthers,
        Minimise, OpenAnything, OpenSite, Overview, Quit, Records, Reload, Services, SiteAssets, ToggleSidebar, Zoom
    ]
);

/// Unpacking a sleeve or reading the database takes hundreds of megabytes for a moment. macOS's
/// own allocator keeps much of that once it is freed; this one gives it back.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The record collection, its enrichment and its upkeep in one window.
#[derive(Parser)]
#[command(name = "scrapper-desktop", version)]
struct Args {
    /// config.json to use (default: found as `scrapper` finds it)
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Light or dark, whatever the system is set to
    #[arg(long, value_enum)]
    appearance: Option<look::Appearance>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    desk::use_login_path();
    // A service's warnings belong in the log of the job that called it.
    scrapper::logging::init("INFO");
    let opened = Config::load(args.config.as_deref()).and_then(Workbench::open);
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).with_quit_mode(QuitMode::LastWindowClosed).run(move |cx| {
        gpui_kit::init(cx);
        look::choose(args.appearance, cx);
        match opened {
            Ok(workbench) => {
                desk::open(workbench, cx);
                bind_keys(cx);
                cx.on_action(|_: &Quit, cx| shell::quit(cx));
                cx.on_action(|_: &Hide, cx| cx.hide());
                cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
                cx.on_action(|_: &OpenSite, cx| cx.open_url(ui::SITE));
                set_menus(cx);
                shell::open(cx);
            }
            Err(e) => shell::open_failure(format!("{e:#}"), cx),
        }
        // Being driven by a script is no reason to take the screen.
        if !(cfg!(feature = "driver") && std::env::var_os("GPUI_KIT_DRIVER").is_some()) {
            cx.activate(true);
        }
    });
    Ok(())
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-w", Close, None),
        KeyBinding::new("cmd-m", Minimise, None),
        KeyBinding::new("cmd-k", OpenAnything, None),
        KeyBinding::new("cmd-f", Find, None),
        KeyBinding::new("cmd-r", Reload, None),
        KeyBinding::new("cmd-n", AddRelease, None),
        KeyBinding::new("cmd-[", Back, None),
        KeyBinding::new("cmd-]", Forward, None),
        KeyBinding::new("ctrl-cmd-s", ToggleSidebar, None),
        KeyBinding::new("cmd-1", Overview, None),
        KeyBinding::new("cmd-2", Records, None),
        KeyBinding::new("cmd-3", Artists, None),
        KeyBinding::new("cmd-4", Boxsets, None),
        KeyBinding::new("cmd-5", Arrivals, None),
        KeyBinding::new("cmd-6", Gaps, None),
        KeyBinding::new("cmd-7", Activity, None),
        KeyBinding::new("cmd-8", Commands, None),
        KeyBinding::new("cmd-9", Database, None),
    ]);
    question::bind_keys(cx);
}

fn set_menus(cx: &mut App) {
    use component::input;
    let menu = |name: &'static str, items| Menu { name: name.into(), items, disabled: false };
    cx.set_menus([
        menu(
            "Scrapper",
            vec![
                MenuItem::action("Hide Scrapper", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::separator(),
                MenuItem::action("Quit Scrapper", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("Add a Release…", AddRelease),
                MenuItem::action("Open Anything…", OpenAnything),
                MenuItem::separator(),
                MenuItem::action("Close Window", Close),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
                MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
                MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Find…", Find),
            ],
        ),
        menu(
            "Go",
            vec![
                MenuItem::action("Back", Back),
                MenuItem::action("Forward", Forward),
                MenuItem::action("Reload", Reload),
                MenuItem::separator(),
                MenuItem::action("Overview", Overview),
                MenuItem::action("Records", Records),
                MenuItem::action("Artists", Artists),
                MenuItem::action("Box Sets", Boxsets),
                MenuItem::separator(),
                MenuItem::action("Arrivals", Arrivals),
                MenuItem::action("Gaps", Gaps),
                MenuItem::action("Activity", Activity),
                MenuItem::separator(),
                MenuItem::action("Commands", Commands),
                MenuItem::action("Site Assets", SiteAssets),
                MenuItem::action("Database", Database),
                MenuItem::action("Services", Services),
            ],
        ),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimise", Minimise),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Show or Hide Sidebar", ToggleSidebar),
            ],
        ),
        menu("Help", vec![MenuItem::action("russ.fm", OpenSite)]),
    ]);
}

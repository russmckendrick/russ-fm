//! What every screen shares: the workbench, the tokio runtime its jobs run on, and ways to read
//! from it and start things without holding up the window.

use std::future::Future;
use std::sync::Arc;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use scrapper::workbench::{self, Workbench};

use crate::artwork::Artwork;
use crate::shell::{self, Route};
use crate::store::Store;

/// Threads for reading files and the database. More than [`crate::artwork`] decodes at once, so
/// pictures never hold up a screen.
const READERS: usize = 16;

pub struct Desk {
    pub workbench: Arc<Workbench>,
    pub runtime: tokio::runtime::Handle,
    pub store: Entity<Store>,
    pub artwork: Entity<Artwork>,
}

impl Global for Desk {}

/// Why something couldn't be shown or started, in words.
#[derive(Debug, Clone)]
pub struct Fault {
    pub message: SharedString,
    pub not_found: bool,
    /// The job already doing it.
    pub busy: Option<u64>,
}

impl From<workbench::Error> for Fault {
    fn from(e: workbench::Error) -> Self {
        let busy = match e {
            workbench::Error::Busy(id) => Some(id),
            _ => None,
        };
        let message = match busy {
            Some(_) => "One of these is running already".to_string(),
            None => sentence(&e.to_string()),
        };
        Self { message: message.into(), not_found: matches!(e, workbench::Error::NotFound(_)), busy }
    }
}

pub type Outcome<T> = Result<T, Fault>;

/// Errors are written for the middle of a line; start them like a sentence.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

pub fn open(workbench: Workbench, cx: &mut App) {
    // Never dropped: dropping it would wait for whatever is still running, and quitting shouldn't.
    // Each thread keeps some memory of its own, and tokio would start hundreds for a long scroll.
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().max_blocking_threads(READERS).build();
    let runtime = Box::leak(Box::new(runtime.expect("tokio runtime")));
    let workbench = Arc::new(workbench);
    let store = cx.new(|_| Store::default());
    let artwork = cx.new(|_| Artwork::default());
    cx.set_global(Desk { workbench, runtime: runtime.handle().clone(), store: store.clone(), artwork });
    store.update(cx, |store, cx| store.watch(cx));
}

pub fn workbench(cx: &App) -> &Arc<Workbench> {
    &cx.global::<Desk>().workbench
}

pub fn store(cx: &App) -> &Entity<Store> {
    &cx.global::<Desk>().store
}

pub fn artwork(cx: &App) -> &Entity<Artwork> {
    &cx.global::<Desk>().artwork
}

/// Read from the workbench on a background thread. Jobs may be started from it too.
pub fn read<T: Send + 'static>(
    cx: &App,
    f: impl FnOnce(&Arc<Workbench>) -> workbench::Result<T> + Send + 'static,
) -> impl Future<Output = Outcome<T>> + 'static {
    let desk = cx.global::<Desk>();
    let workbench = desk.workbench.clone();
    finished(desk.runtime.spawn_blocking(move || f(&workbench)))
}

/// Run something of the workbench's that is async: it calls a service, or locks as it saves.
pub fn call<T: Send + 'static, Fut>(cx: &App, f: impl FnOnce(Arc<Workbench>) -> Fut) -> impl Future<Output = Outcome<T>> + 'static
where
    Fut: Future<Output = workbench::Result<T>> + Send + 'static,
{
    let desk = cx.global::<Desk>();
    finished(desk.runtime.spawn(f(desk.workbench.clone())))
}

async fn finished<T>(work: tokio::task::JoinHandle<workbench::Result<T>>) -> Outcome<T> {
    match work.await {
        Ok(result) => result.map_err(Fault::from),
        Err(e) => Err(Fault { message: format!("It stopped unexpectedly: {e}").into(), not_found: false, busy: None }),
    }
}

/// Start a job. The strip at the foot of the window follows it, so there is nothing to say
/// unless it couldn't start.
pub fn start(window: &mut Window, cx: &mut App, f: impl FnOnce(&Arc<Workbench>) -> workbench::Result<u64> + Send + 'static) {
    let started = read(cx, f);
    window
        .spawn(cx, async move |cx| {
            if let Err(fault) = started.await {
                let _ = cx.update(|window, cx| complain("Couldn’t start that", &fault, window, cx));
            }
        })
        .detach();
}

/// Run `scrapper <args>` as a job.
pub fn run<S: Into<String>>(args: impl IntoIterator<Item = S>, window: &mut Window, cx: &mut App) {
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    start(window, cx, move |wb| wb.run_command(&args));
}

/// Say what went wrong, with a way to the job in the way when that's why.
pub fn complain(title: &'static str, fault: &Fault, window: &mut Window, cx: &mut App) {
    let mut note = Notification::error(fault.message.clone()).title(title);
    if let Some(id) = fault.busy {
        note = Notification::warning(fault.message.clone()).on_click(move |_, window, cx| shell::go(Route::Activity(Some(id)), window, cx));
    }
    window.push_notification(note, cx);
}

/// An app opened from Finder gets a bare PATH; `pnpm` and the upscaler live elsewhere. Take the
/// login shell's.
pub fn use_login_path() {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let asked = std::process::Command::new(shell).args(["-lc", "printf %s \"$PATH\""]).stderr(std::process::Stdio::null()).output();
    let current = std::env::var("PATH").unwrap_or_default();
    let login = asked.ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default();
    let path = merged_path(&current, &login);
    // SAFETY: called first thing in `main`, before anything else runs on another thread.
    unsafe { std::env::set_var("PATH", path) };
}

/// `current`, then what only the login shell has, then Homebrew's.
fn merged_path(current: &str, login: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for dir in current.split(':').chain(login.lines().last().unwrap_or_default().split(':')).chain(["/opt/homebrew/bin", "/usr/local/bin"]) {
        if !dir.is_empty() && !out.contains(&dir) {
            out.push(dir);
        }
    }
    out.join(":")
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_finder_launch_still_finds_homebrew() {
        assert_eq!(merged_path("/usr/bin:/bin", "/opt/homebrew/bin:/usr/bin"), "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin");
        // A shell that prints a greeting first, or fails outright.
        assert_eq!(merged_path("/bin", "hello\n/a:/b"), "/bin:/a:/b:/opt/homebrew/bin:/usr/local/bin");
        assert_eq!(merged_path("/bin", ""), "/bin:/opt/homebrew/bin:/usr/local/bin");
    }

    #[test]
    fn errors_read_as_sentences() {
        assert_eq!(sentence("no release x"), "No release x");
        assert_eq!(sentence(""), "");
    }
}

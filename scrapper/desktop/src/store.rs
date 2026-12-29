//! The library and the jobs, kept current for every screen.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use scrapper::workbench::health::{self, Check};
use scrapper::workbench::jobs::{Envelope, Event, JobSnapshot, JobStatus, PromptAnswer, PromptView};
use scrapper::workbench::library::Library;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use crate::desk;

/// A chatty job logs far faster than anyone reads; take what has piled up this often.
const PACE: Duration = Duration::from_millis(60);

#[derive(Default)]
pub struct Store {
    /// `None` until collection.json has been read once.
    pub library: Option<Arc<Library>>,
    pub library_error: Option<SharedString>,
    /// What is missing or mismatched; `None` until it has been looked for once.
    pub gaps: Option<Arc<Vec<Check>>>,
    pub gaps_error: Option<SharedString>,
    pub looking: bool,
    /// Newest first, without logs.
    pub jobs: Vec<JobSnapshot>,
    /// What each running job last logged.
    said: HashMap<u64, SharedString>,
}

pub enum Changed {
    /// A job ended: what it wrote may be on screen.
    Finished(Box<JobSnapshot>),
    /// collection.json changed.
    Library,
}

impl EventEmitter<Changed> for Store {}

impl Store {
    /// Read the library and follow the jobs for as long as the app runs.
    pub fn watch(&mut self, cx: &mut Context<Self>) {
        let jobs = desk::workbench(cx).jobs.clone();
        let mut events = jobs.subscribe();
        self.reload(cx);
        self.look_for_gaps(cx);
        cx.spawn(async move |store, cx| {
            loop {
                let mut batch = Vec::new();
                match events.recv().await {
                    Ok(event) => batch.push(event),
                    // Too far behind to catch up line by line; the list below is still right.
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
                loop {
                    match events.try_recv() {
                        Ok(event) => batch.push(event),
                        Err(TryRecvError::Lagged(_)) => {}
                        Err(_) => break,
                    }
                }
                let list = jobs.list();
                if store.update(cx, |store, cx| store.take(list, batch, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(PACE).await;
            }
        })
        .detach();
    }

    fn take(&mut self, list: Vec<JobSnapshot>, batch: Vec<Envelope>, cx: &mut Context<Self>) {
        // A lagged feed can lose the end of a job, so endings are read from the list.
        let was_running: Vec<u64> = self.running().map(|j| j.id).collect();
        let mut ended: Vec<u64> = was_running;
        for envelope in batch {
            match envelope.event {
                Event::Log { job_id, line } => {
                    self.said.insert(job_id, line.trim().to_string().into());
                }
                Event::JobFinished { job } if !ended.contains(&job.id) => ended.push(job.id),
                _ => {}
            }
        }
        self.jobs = list;
        let ended: Vec<JobSnapshot> = self.jobs.iter().filter(|j| ended.contains(&j.id) && j.status != JobStatus::Running).cloned().collect();
        if !ended.is_empty() {
            self.reload(cx);
            self.look_for_gaps(cx);
        }
        for job in ended {
            self.said.remove(&job.id);
            cx.emit(Changed::Finished(Box::new(job)));
        }
        cx.notify();
    }

    /// Read collection.json again if it has changed: after a job or a save, or when the window
    /// comes forward, as the command line writes it too.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let read = desk::read(cx, |wb| Ok(wb.library.get()?));
        cx.spawn(async move |store, cx| {
            let library = read.await;
            let _ = store.update(cx, |store, cx| match library {
                Ok(library) => {
                    if store.library.as_ref().is_some_and(|old| Arc::ptr_eq(old, &library)) {
                        return;
                    }
                    (store.library, store.library_error) = (Some(library), None);
                    cx.emit(Changed::Library);
                    cx.notify();
                }
                Err(fault) => {
                    store.library_error = Some(fault.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Run the data-health checks again: a second or so over the whole collection.
    pub fn look_for_gaps(&mut self, cx: &mut Context<Self>) {
        self.looking = true;
        let found = desk::read(cx, |wb| Ok(health::run(wb)?));
        cx.spawn(async move |store, cx| {
            let found = found.await;
            let _ = store.update(cx, |store, cx| {
                store.looking = false;
                match found {
                    Ok(gaps) => (store.gaps, store.gaps_error) = (Some(Arc::new(gaps)), None),
                    Err(fault) => store.gaps_error = Some(fault.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn running(&self) -> impl Iterator<Item = &JobSnapshot> {
        self.jobs.iter().filter(|j| j.status == JobStatus::Running)
    }

    /// Whether a job with this title is running: what a button that started it asks.
    pub fn doing(&self, title: &str) -> bool {
        self.running().any(|j| j.title == title)
    }

    pub fn last_said(&self, id: u64) -> Option<SharedString> {
        self.said.get(&id).cloned()
    }

    /// The oldest question waiting, so they are answered in the order they were asked.
    pub fn question(&self) -> Option<(&JobSnapshot, &PromptView)> {
        self.jobs.iter().rev().find_map(|j| j.prompt.as_ref().map(|p| (j, p)))
    }

    pub fn answer(&mut self, job: u64, prompt: u64, answer: PromptAnswer, cx: &mut Context<Self>) {
        // An error means the question went away first (the job was stopped), which is fine.
        let _ = desk::workbench(cx).jobs.answer(job, prompt, answer);
        self.jobs = desk::workbench(cx).jobs.list();
        cx.notify();
    }

    pub fn stop(&mut self, job: u64, cx: &mut Context<Self>) {
        desk::workbench(cx).jobs.cancel(job);
    }
}

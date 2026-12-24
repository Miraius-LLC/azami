//! Poll Picker reads alongside terminal input so leaving a view cancels its load.

use std::{future::Future, pin::Pin};

use tokio::sync::mpsc;

pub type Pending<T> = Pin<Box<dyn Future<Output = T>>>;

pub struct Updates<T> {
    read: Option<Pending<()>>,
    updates: mpsc::UnboundedReceiver<T>,
}

impl<T> Updates<T> {
    pub fn start<R: Future<Output = ()> + 'static>(
        read: impl FnOnce(mpsc::UnboundedSender<T>) -> R,
    ) -> Self {
        let (send, updates) = mpsc::unbounded_channel();
        Self {
            read: Some(Box::pin(read(send))),
            updates,
        }
    }

    pub async fn next(&mut self) -> T {
        std::future::poll_fn(|cx| {
            if let Some(read) = &mut self.read
                && read.as_mut().poll(cx).is_ready()
            {
                self.read = None;
            }
            self.updates
                .poll_recv(cx)
                .map(|update| update.expect("Pane load sends its final update before closing"))
        })
        .await
    }
}

pub struct Directory<Row, Detail> {
    pub rows: Vec<Row>,
    pub focus: usize,
    pub next: String,
    pub detail: Option<Detail>,
    pub loaded: bool,
}

impl<Row, Detail> Default for Directory<Row, Detail> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            focus: 0,
            next: String::new(),
            detail: None,
            loaded: false,
        }
    }
}

impl<Row, Detail> Directory<Row, Detail> {
    pub fn apply_page(
        &mut self,
        more: bool,
        rows: Vec<Row>,
        next: String,
        id: impl Fn(&Row) -> &str,
    ) {
        let selected = self.rows.get(self.focus).map(|row| id(row).to_owned());
        if !more {
            self.rows.clear();
            self.detail = None;
        }
        let mut known: std::collections::HashSet<_> =
            self.rows.iter().map(|row| id(row).to_owned()).collect();
        self.rows.extend(
            rows.into_iter()
                .filter(|row| known.insert(id(row).to_owned())),
        );
        self.next = next;
        self.focus = selected
            .and_then(|selected| self.rows.iter().position(|row| id(row) == selected))
            .unwrap_or_default();
        self.loaded = true;
    }

    pub fn move_focus(&mut self, forward: bool) {
        self.focus = if forward {
            (self.focus + 1).min(self.rows.len().saturating_sub(1))
        } else {
            self.focus.saturating_sub(1)
        };
        self.detail = None;
    }
}

pub async fn finish_pane_read(
    panes: impl Future<Output = Result<bool, &'static str>>,
    team: impl Future<Output = Result<(), &'static str>>,
    timeout: &'static str,
) -> Option<&'static str> {
    tokio::pin!(panes, team);
    let (panes, team) = tokio::select! {
        biased;
        panes = &mut panes => {
            let team = if panes == Ok(true) { Ok(()) } else { team.await };
            (panes, team)
        }
        team = &mut team => (panes.await, team),
    };
    if panes == Err(timeout) || team == Err(timeout) {
        Some(timeout)
    } else if panes == Ok(true) {
        None
    } else {
        panes.err().or_else(|| team.err())
    }
}

pub enum ReadUpdate<Pane, Page> {
    Pane(Pane),
    Page(Page),
}

pub async fn next_ready<Pane, Page>(
    panes: &mut Option<Updates<Pane>>,
    directory: &mut Option<Pending<Page>>,
) -> ReadUpdate<Pane, Page> {
    let panes = async {
        match panes {
            Some(load) => load.next().await,
            None => std::future::pending().await,
        }
    };
    let directory = async {
        match directory {
            Some(read) => read.await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        update = panes => ReadUpdate::Pane(update),
        page = directory => ReadUpdate::Page(page),
    }
}

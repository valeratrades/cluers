//! The current conversation: the one session typed chat and the capture both feed. See ARCHITECTURE.md.
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::db::queries::{self, NewTurn};
use crate::db::schema::Conversation;
use crate::db::Db;
use crate::llm::provider::HistoryMessage;

#[derive(Default)]
struct Session {
    epoch: u64, // bumped on every switch, so a turn asked before it is not recorded into the next conversation
    current: Option<Conversation>,
    carry: String,
}

#[derive(Clone, Default)]
pub struct SessionState(Arc<Mutex<Session>>);

/// Where a turn was asked: `record` persists it there.
pub(crate) struct Asked {
    epoch: u64,
    id: Option<String>,
}

impl Session {
    fn ask(&self) -> (Asked, Vec<HistoryMessage>) {
        let history = self.current.iter().flat_map(|c| &c.messages);
        let history = history.map(|m| HistoryMessage { role: m.role, content: m.content.clone() }).collect();
        (Asked { epoch: self.epoch, id: self.current.as_ref().map(|c| c.id.clone()) }, history)
    }

    /// Whether `current` changed.
    fn record(&mut self, conn: &mut Connection, asked: Asked, turn: NewTurn) -> Result<bool, crate::db::DbError> {
        if asked.epoch != self.epoch {
            queries::append_turn(conn, asked.id.as_deref(), turn)?;
            return Ok(false);
        }
        let id = queries::append_turn(conn, self.current.as_ref().map(|c| c.id.as_str()), turn)?;
        self.current = Some(queries::load_conversation(conn, &id)?);
        Ok(true)
    }

    fn switch(&mut self, to: Option<Conversation>) {
        self.epoch += 1;
        self.current = to;
        self.carry.clear();
    }
}

impl SessionState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Session> {
        self.0.lock().expect("session mutex poisoned")
    }

    pub(crate) fn ask(&self) -> (Asked, Vec<HistoryMessage>) {
        self.lock().ask()
    }

    pub(crate) fn carry(&self) -> String {
        self.lock().carry.clone()
    }

    pub(crate) fn set_carry(&self, carry: String) {
        self.lock().carry = carry;
    }
}

fn emit(app: &AppHandle, s: &Session) -> Result<(), String> {
    app.emit("conversation-changed", &s.current).map_err(|e| e.to_string())
}

/// Lock order: db connection, then session.
async fn with_session<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&mut Connection, &mut Session) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let session = app.state::<SessionState>().inner().clone();
    app.state::<Db>()
        .with_conn(move |c| Ok(f(c, &mut session.lock())))
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) async fn record(app: &AppHandle, asked: Asked, turn: NewTurn) -> Result<(), String> {
    let app2 = app.clone();
    with_session(app, move |c, s| match s.record(c, asked, turn).map_err(|e| e.to_string())? {
        true => emit(&app2, s),
        false => Ok(()),
    })
    .await
}

/// After `id` (None: every conversation) was deleted.
pub(crate) fn forget(app: &AppHandle, id: Option<&str>) -> Result<(), String> {
    let state = app.state::<SessionState>();
    let mut s = state.lock();
    let Some(current) = &s.current else { return Ok(()) };
    if id.is_some_and(|id| id != current.id) {
        return Ok(());
    }
    s.switch(None);
    emit(app, &s)
}

#[tauri::command]
pub fn current_conversation(state: State<'_, SessionState>) -> Option<Conversation> {
    state.lock().current.clone()
}

#[tauri::command]
pub fn new_conversation(app: AppHandle) -> Result<(), String> {
    let state = app.state::<SessionState>();
    let mut s = state.lock();
    s.switch(None);
    emit(&app, &s)
}

#[tauri::command]
pub async fn open_conversation(app: AppHandle, id: String) -> Result<(), String> {
    let app2 = app.clone();
    with_session(&app, move |c, s| {
        if s.current.as_ref().is_some_and(|cur| cur.id == id) {
            return Ok(());
        }
        let conversation = queries::load_conversation(c, &id).map_err(|e| e.to_string())?;
        s.switch(Some(conversation));
        emit(&app2, s)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(user: &str) -> NewTurn {
        NewTurn { user: user.into(), attached_files: Vec::new(), assistant: format!("re {user}") }
    }

    /// "title: user messages"
    fn show(c: &Conversation) -> String {
        let users: Vec<_> = c.messages.iter().step_by(2).map(|m| m.content.as_str()).collect();
        format!("{}: {}", c.title, users.join(" "))
    }

    fn fresh() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrations::run_migrations(&mut conn).unwrap();
        conn
    }

    #[test]
    fn record_lands_where_asked() {
        enum Step {
            Ask(usize),
            Record(usize, &'static str),
            Switch,
        }
        use Step::*;
        #[rustfmt::skip]
        let cases: &[(&str, &[Step], &[&str], Option<&str>)] = &[ // (name, script, conversations, current's)
            ("one session", &[Ask(0), Record(0, "a"), Ask(1), Record(1, "b")], &["a: a b"], Some("a: a b")),
            ("two asks before the first record", &[Ask(0), Ask(1), Record(0, "a"), Record(1, "b")], &["a: a b"], Some("a: a b")),
            ("switched mid-answer, unsaved", &[Ask(0), Switch, Record(0, "a")], &["a: a"], None),
            ("switched mid-answer, saved", &[Ask(0), Record(0, "a"), Ask(1), Switch, Ask(2), Record(1, "b"), Record(2, "c")], &["a: a b", "c: c"], Some("c: c")),
        ];
        for (name, script, want, want_current) in cases {
            let mut conn = fresh();
            let mut s = Session::default();
            let mut asked: Vec<Option<Asked>> = (0..3).map(|_| None).collect();
            for step in *script {
                match *step {
                    Ask(i) => asked[i] = Some(s.ask().0),
                    Record(i, user) => {
                        s.record(&mut conn, asked[i].take().unwrap(), turn(user)).unwrap();
                    }
                    Switch => s.switch(None),
                }
            }
            let mut all: Vec<_> = queries::list_conversation_summaries(&conn)
                .unwrap()
                .iter()
                .map(|c| show(&queries::load_conversation(&conn, &c.id).unwrap()))
                .collect();
            all.sort();
            assert_eq!(all, *want, "{name}");
            assert_eq!(s.current.as_ref().map(show).as_deref(), *want_current, "{name}");
        }
    }

    #[test]
    fn ask_carries_the_current_history() {
        let mut conn = fresh();
        let mut s = Session::default();
        let (asked, history) = s.ask();
        assert!(history.is_empty());
        s.record(&mut conn, asked, turn("a")).unwrap();
        let (_, history) = s.ask();
        let got: Vec<_> = history.iter().map(|m| (m.role, m.content.as_str())).collect();
        use crate::db::schema::Role;
        assert_eq!(got, [(Role::User, "a"), (Role::Assistant, "re a")]);
    }
}

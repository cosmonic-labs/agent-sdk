//! A session test host for the local WIT. Stamps are kept with the records.
//! The agent binding exposes no author argument. Host writes stay internal.
use std::collections::HashMap;

wasmtime::component::bindgen!({
    path: "wit-session",
    world: "session-under-test",
    imports: { default: trappable },
    require_store_data_send: true,
});

pub use cosmonic::agent::session;
use session::{
    Author, CommitOptions, CommitResult, Entry, Error, HostOrigin, JournalEnd, NewEntry,
};

#[derive(Clone, Eq, Hash, PartialEq)]
enum Writer {
    Host,
    Component(String),
}

#[derive(Default)]
pub struct Session {
    pub entries: Vec<Entry>,
    pub state: Option<session::State>,
    seq: u64,
    versions: u64,
    commits: HashMap<(Writer, String), CommitResult>,
}

pub struct Agent<'a> {
    session: &'a mut Session,
    identity: String,
}

impl Agent<'_> {
    pub fn commit(
        &mut self,
        entries: Vec<NewEntry>,
        state: Option<Vec<u8>>,
        options: CommitOptions,
    ) -> Result<CommitResult, Error> {
        if entries.iter().any(|e| e.kind.starts_with("host.")) {
            return Err(Error::InvalidArgument(
                "host.* is reserved for the host".into(),
            ));
        }
        self.session.write(
            Author::Component(self.identity.clone()),
            entries,
            state,
            options,
        )
    }
}

fn same_end(a: &JournalEnd, b: &JournalEnd) -> bool {
    match (a, b) {
        (JournalEnd::Empty, JournalEnd::Empty) => true,
        (JournalEnd::At(a), JournalEnd::At(b)) => a == b,
        _ => false,
    }
}

impl Session {
    // The test host supplies the identity when it binds the agent.
    pub fn agent(&mut self, identity: &str) -> Agent<'_> {
        Agent {
            session: self,
            identity: identity.into(),
        }
    }

    pub fn host_write(
        &mut self,
        origin: HostOrigin,
        entries: Vec<NewEntry>,
        state: Option<Vec<u8>>,
        options: CommitOptions,
    ) -> Result<CommitResult, Error> {
        self.write(Author::Host(origin), entries, state, options)
    }

    pub fn end(&self) -> JournalEnd {
        self.entries
            .last()
            .map(|e| JournalEnd::At(e.seq))
            .unwrap_or(JournalEnd::Empty)
    }

    pub fn current(&self) -> session::Snapshot {
        session::Snapshot {
            state: self.state.clone(),
            end: self.end(),
        }
    }

    pub fn read(&self, start: u64, max: u32) -> Vec<Entry> {
        self.entries
            .iter()
            .filter(|e| e.seq >= start)
            .take(max as usize)
            .cloned()
            .collect()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.state = None;
        self.commits.clear();
    }

    fn write(
        &mut self,
        author: Author,
        entries: Vec<NewEntry>,
        state: Option<Vec<u8>>,
        options: CommitOptions,
    ) -> Result<CommitResult, Error> {
        if options
            .commit_id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 128)
        {
            return Err(Error::InvalidArgument(
                "commit-id must be 1 to 128 bytes of UTF-8".into(),
            ));
        }
        // Only the bound agent and the internal host path call write.
        // All host origins share one namespace, apart from every component.
        let writer = match &author {
            Author::Host(_) => Writer::Host,
            Author::Component(identity) => Writer::Component(identity.clone()),
            _ => unreachable!("retained authors cannot write"),
        };
        if let Some(id) = &options.commit_id
            && let Some(result) = self.commits.get(&(writer.clone(), id.clone()))
        {
            return Ok(result.clone());
        }
        if state.is_some() && (options.require_state.is_none() || options.require_end.is_none()) {
            return Err(Error::InvalidArgument(
                "a state write requires both conditions".into(),
            ));
        }
        if options
            .require_end
            .as_ref()
            .is_some_and(|end| !same_end(end, &self.end()))
        {
            return Ok(CommitResult::Stale(self.current()));
        }
        if let Some(condition) = options.require_state {
            let matches = match condition {
                session::StateCondition::Absent => self.state.is_none(),
                session::StateCondition::Version(v) => {
                    self.state.as_ref().is_some_and(|s| s.version == v)
                }
            };
            if !matches {
                return Ok(CommitResult::Stale(self.current()));
            }
        }
        for entry in entries {
            self.seq += 1;
            self.entries.push(Entry {
                seq: self.seq,
                author: author.clone(),
                at_ms: 0,
                kind: entry.kind,
                data: entry.data,
            });
        }
        let version = state.map(|value| {
            self.versions += 1;
            let version = format!("v{}", self.versions);
            self.state = Some(session::State {
                value,
                author,
                version: version.clone(),
                through: self.end(),
            });
            version
        });
        let result = CommitResult::Committed(session::Committed {
            end: self.end(),
            version,
        });
        if let Some(id) = options.commit_id {
            self.commits.insert((writer, id), result.clone());
        }
        Ok(result)
    }
}

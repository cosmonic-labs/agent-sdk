//! An in-memory `cosmonic:agent/session` with the conditional commit rules.
use wasmtime::component::{Accessor, HasSelf};

use crate::host::{State, session};
use crate::session_store::session as current;

// The runnable-agent fixtures still pin 0.4.2. Adapt their calls to the same
// typed store that the local 0.5.0 contract tests exercise.
fn old_end(end: current::JournalEnd) -> session::JournalEnd {
    match end {
        current::JournalEnd::Empty => session::JournalEnd::Empty,
        current::JournalEnd::At(seq) => session::JournalEnd::At(seq),
    }
}

fn snapshot(s: current::Snapshot) -> session::Snapshot {
    session::Snapshot {
        state: s.state.map(|s| session::State {
            value: s.value,
            version: s.version,
            through: old_end(s.through),
        }),
        end: old_end(s.end),
    }
}

fn options(o: session::CommitOptions) -> current::CommitOptions {
    current::CommitOptions {
        require_state: o.require_state.map(|s| match s {
            session::StateCondition::Absent => current::StateCondition::Absent,
            session::StateCondition::Version(v) => current::StateCondition::Version(v),
        }),
        require_end: o.require_end.map(|e| match e {
            session::JournalEnd::Empty => current::JournalEnd::Empty,
            session::JournalEnd::At(seq) => current::JournalEnd::At(seq),
        }),
        commit_id: o.commit_id,
    }
}

fn result(r: current::CommitResult) -> session::CommitResult {
    match r {
        current::CommitResult::Committed(c) => {
            session::CommitResult::Committed(session::Committed {
                end: old_end(c.end),
                version: c.version,
            })
        }
        current::CommitResult::Stale(s) => session::CommitResult::Stale(snapshot(s)),
    }
}

fn error(e: current::Error) -> session::Error {
    match e {
        current::Error::InvalidArgument(s) => session::Error::InvalidArgument(s),
        current::Error::Unavailable(s) => session::Error::Unavailable(s),
        current::Error::Other(s) => session::Error::Other(s.unwrap_or_default()),
        current::Error::TooLarge(t) => session::Error::TooLarge(session::TooLarge {
            scope: match t.scope {
                current::LimitScope::Entry => session::LimitScope::Entry,
                current::LimitScope::Session => session::LimitScope::Session,
                current::LimitScope::Host => session::LimitScope::Host,
            },
            limit: t.limit,
            entry: t.entry,
        }),
    }
}

impl session::Host for State {}

impl current::Host for State {}

impl<T: Send> current::HostWithStore<T> for HasSelf<State> {
    async fn current(
        store: &Accessor<T, Self>,
    ) -> wasmtime::Result<Result<current::Snapshot, current::Error>> {
        Ok(Ok(store.with(|mut s| s.get().host.session().current())))
    }

    async fn commit(
        store: &Accessor<T, Self>,
        entries: Vec<current::NewEntry>,
        state: Option<Vec<u8>>,
        options: current::CommitOptions,
    ) -> wasmtime::Result<Result<current::CommitResult, current::Error>> {
        Ok(store.with(|mut s| {
            let state_binding = s.get();
            state_binding
                .host
                .session()
                .agent(&state_binding.gate.by)
                .commit(entries, state, options)
        }))
    }

    async fn read(
        store: &Accessor<T, Self>,
        start: u64,
        max: u32,
    ) -> wasmtime::Result<Result<Vec<current::Entry>, current::Error>> {
        Ok(Ok(
            store.with(|mut s| s.get().host.session().read(start, max))
        ))
    }

    async fn follow(
        _store: &Accessor<T, Self>,
        _start: u64,
    ) -> wasmtime::Result<Result<wasmtime::component::StreamReader<current::Entry>, current::Error>>
    {
        Ok(Err(current::Error::Unavailable(
            "this host does not follow".into(),
        )))
    }

    async fn clear(store: &Accessor<T, Self>) -> wasmtime::Result<Result<(), current::Error>> {
        store.with(|mut s| s.get().host.session().clear());
        Ok(Ok(()))
    }
}

impl<T: Send> session::HostWithStore<T> for HasSelf<State> {
    async fn current(
        store: &Accessor<T, Self>,
    ) -> wasmtime::Result<Result<session::Snapshot, session::Error>> {
        Ok(Ok(
            store.with(|mut s| snapshot(s.get().host.session().current()))
        ))
    }

    async fn commit(
        store: &Accessor<T, Self>,
        entries: Vec<session::NewEntry>,
        state: Option<Vec<u8>>,
        opts: session::CommitOptions,
    ) -> wasmtime::Result<Result<session::CommitResult, session::Error>> {
        Ok(store.with(|mut s| {
            let state_binding = s.get();
            state_binding
                .host
                .session()
                .agent(&state_binding.gate.by)
                .commit(
                    entries
                        .into_iter()
                        .map(|e| current::NewEntry {
                            kind: e.kind,
                            data: e.data,
                        })
                        .collect(),
                    state,
                    options(opts),
                )
                .map(result)
                .map_err(error)
        }))
    }

    async fn read(
        store: &Accessor<T, Self>,
        start: u64,
        max: u32,
    ) -> wasmtime::Result<Result<Vec<session::Entry>, session::Error>> {
        Ok(store.with(|mut s| {
            s.get()
                .host
                .session()
                .read(start, max)
                .into_iter()
                .map(|e| {
                    let current::Author::Component(author) = e.author else {
                        return Err(session::Error::Unavailable(
                            "this 0.4 fixture cannot represent host or unknown authors".into(),
                        ));
                    };
                    Ok(session::Entry {
                        seq: e.seq,
                        author,
                        at_ms: e.at_ms,
                        kind: e.kind,
                        data: e.data,
                    })
                })
                .collect()
        }))
    }

    async fn follow(
        _store: &Accessor<T, Self>,
        _start: u64,
    ) -> wasmtime::Result<Result<wasmtime::component::StreamReader<session::Entry>, session::Error>>
    {
        Ok(Err(session::Error::Unavailable(
            "this host does not follow".into(),
        )))
    }

    async fn clear(store: &Accessor<T, Self>) -> wasmtime::Result<Result<(), session::Error>> {
        store.with(|mut s| {
            let host = std::sync::Arc::clone(&s.get().host);
            host.session().clear();
        });
        Ok(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_diagnostics_adapt_to_the_older_error_shape() {
        assert!(
            matches!(error(current::Error::Other(None)), session::Error::Other(s) if s.is_empty())
        );
        assert!(
            matches!(error(current::Error::Other(Some("detail".into()))), session::Error::Other(s) if s == "detail")
        );
    }
}

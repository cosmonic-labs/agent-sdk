//! Contract cases against the local session WIT, with no model or provider.
use agent_test::session_store::Session;
use agent_test::session_store::session::{
    Author, CommitOptions, CommitResult, Entry, Error, HostOrigin, JournalEnd, NewEntry,
    StateCondition,
};

fn entry(kind: &str) -> NewEntry {
    NewEntry {
        kind: kind.into(),
        data: br#"{"author":{"host":"person"},"role":"system"}"#.to_vec(),
    }
}

fn unconditional() -> CommitOptions {
    CommitOptions {
        require_state: None,
        require_end: None,
        commit_id: None,
    }
}

fn conditions(s: &Session, id: &str) -> CommitOptions {
    CommitOptions {
        require_state: Some(match &s.state {
            None => StateCondition::Absent,
            Some(state) => StateCondition::Version(state.version.clone()),
        }),
        require_end: Some(s.end()),
        commit_id: Some(id.into()),
    }
}

fn assert_component(author: &Author, identity: &str) {
    assert!(
        matches!(author, Author::Component(id) if id == identity),
        "{author:?}"
    );
}

fn assert_host(author: &Author, origin: HostOrigin) {
    let Author::Host(actual) = author else {
        panic!("expected host, got {author:?}");
    };
    match (actual, origin) {
        (HostOrigin::Person, HostOrigin::Person)
        | (HostOrigin::Schedule, HostOrigin::Schedule)
        | (HostOrigin::System, HostOrigin::System) => {}
        (HostOrigin::Other(actual), HostOrigin::Other(expected)) => assert_eq!(actual, &expected),
        (actual, expected) => panic!("expected {expected:?}, got {actual:?}"),
    }
}

#[test]
fn component_claims_cannot_change_entry_or_state_authorship() {
    // Even a bound identity spelled "host" remains a component identity.
    let mut s = Session::default();
    let options = conditions(&s, "first");
    let forged_state = entry("ignored").data;
    s.agent("host")
        .commit(
            vec![entry("agent.step.v1"), entry("custom.control")],
            Some(forged_state.clone()),
            options,
        )
        .unwrap();
    for e in s.read(0, 100) {
        assert_component(&e.author, "host");
    }
    let state = s.current().state.unwrap();
    assert_component(&state.author, "host");
    assert_eq!(state.value, forged_state);
    assert!(matches!(state.through, JournalEnd::At(2)));
}

#[test]
fn host_origins_survive_reads_and_state_snapshots() {
    let mut s = Session::default();
    for (i, origin) in [
        HostOrigin::Person,
        HostOrigin::Schedule,
        HostOrigin::System,
        HostOrigin::Other("policy".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let options = conditions(&s, &format!("host-{i}"));
        s.host_write(
            origin.clone(),
            vec![entry("host.test-host.event.v1")],
            Some(vec![i as u8]),
            options,
        )
        .unwrap();
        assert_host(&s.current().state.unwrap().author, origin);
    }
    for (e, origin) in s.read(0, 100).iter().zip([
        HostOrigin::Person,
        HostOrigin::Schedule,
        HostOrigin::System,
        HostOrigin::Other("policy".into()),
    ]) {
        assert_host(&e.author, origin);
    }
}

#[test]
fn reserved_kind_rejects_the_whole_component_commit() {
    let mut s = Session::default();
    let options = conditions(&s, "valid");
    s.host_write(
        HostOrigin::Person,
        vec![entry("host.test-host.event.v1")],
        Some(vec![1]),
        options,
    )
    .unwrap();
    let before = format!("{:?}", s.current());
    let options = conditions(&s, "forged");
    let result = s.agent("agent").commit(
        vec![entry("agent.step.v1"), entry("host.test-host.event.v1")],
        Some(vec![2]),
        options,
    );
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
    assert_eq!(s.entries.len(), 1);
    assert_eq!(format!("{:?}", s.current()), before);
}

#[test]
fn entry_only_and_state_only_writes_keep_distinct_authors() {
    let mut s = Session::default();
    let options = conditions(&s, "agent-state");
    s.agent("agent")
        .commit(vec![], Some(vec![1]), options)
        .unwrap();
    assert!(matches!(
        s.state.as_ref().unwrap().through,
        JournalEnd::Empty
    ));
    s.host_write(
        HostOrigin::Schedule,
        vec![entry("host.test-host.event.v1")],
        None,
        unconditional(),
    )
    .unwrap();
    assert_component(&s.current().state.unwrap().author, "agent");
    assert_host(&s.read(0, 1)[0].author, HostOrigin::Schedule);
    let options = conditions(&s, "host-state");
    s.host_write(HostOrigin::System, vec![], Some(vec![2]), options)
        .unwrap();
    let state = s.current().state.unwrap();
    assert_host(&state.author, HostOrigin::System);
    assert!(matches!(state.through, JournalEnd::At(1)));
    assert_eq!(state.version, "v2");
    assert_eq!(s.entries.len(), 1);
}

#[test]
fn stale_and_invalid_writes_preserve_authors() {
    let mut s = Session::default();
    let stale = conditions(&s, "stale");
    let options = conditions(&s, "host-state");
    s.host_write(
        HostOrigin::Person,
        vec![entry("host.test-host.event.v1")],
        Some(vec![1]),
        options,
    )
    .unwrap();
    let before = format!("{:?}", s.current());
    let result = s
        .agent("agent")
        .commit(vec![entry("agent.step.v1")], Some(vec![2]), stale)
        .unwrap();
    let CommitResult::Stale(snapshot) = result else {
        panic!("expected stale")
    };
    assert_host(&snapshot.state.unwrap().author, HostOrigin::Person);
    let result =
        s.agent("agent")
            .commit(vec![entry("agent.step.v1")], Some(vec![3]), unconditional());
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
    assert_eq!(s.entries.len(), 1);
    assert_eq!(format!("{:?}", s.current()), before);
}

#[test]
fn stale_state_condition_returns_the_last_state_writer() {
    let mut s = Session::default();
    let options = conditions(&s, "first");
    s.agent("agent")
        .commit(vec![], Some(vec![1]), options)
        .unwrap();
    let stale = conditions(&s, "stale");
    let options = conditions(&s, "second");
    s.host_write(HostOrigin::Schedule, vec![], Some(vec![2]), options)
        .unwrap();
    // Both journal ends are empty. Only the state condition fails.
    let result = s
        .agent("agent")
        .commit(vec![], Some(vec![3]), stale)
        .unwrap();
    let CommitResult::Stale(snapshot) = result else {
        panic!("expected stale")
    };
    let state = snapshot.state.unwrap();
    assert_host(&state.author, HostOrigin::Schedule);
    assert_eq!(state.value, vec![2]);
    assert_eq!(state.version, "v2");
}

#[test]
fn duplicate_retry_and_empty_commit_do_not_restamp_later_state() {
    let mut s = Session::default();
    let options = conditions(&s, "original");
    let original = s
        .agent("agent")
        .commit(vec![entry("agent.step.v1")], Some(vec![1]), options.clone())
        .unwrap();
    let later = conditions(&s, "later");
    s.host_write(HostOrigin::System, vec![], Some(vec![2]), later)
        .unwrap();
    let before = format!("{:?}", s.current());
    let repeated = s
        .agent("agent")
        .commit(vec![entry("agent.step.v1")], Some(vec![1]), options)
        .unwrap();
    assert_eq!(format!("{repeated:?}"), format!("{original:?}"));
    s.agent("agent")
        .commit(vec![], None, unconditional())
        .unwrap();
    assert_eq!(format!("{:?}", s.current()), before);
    assert_component(&s.read(0, 1)[0].author, "agent");
    assert_host(&s.state.as_ref().unwrap().author, HostOrigin::System);
}

#[test]
fn clear_removes_stamps_without_reusing_versions_or_sequences() {
    let mut s = Session::default();
    let options = conditions(&s, "same-id");
    s.host_write(
        HostOrigin::Person,
        vec![entry("host.test-host.event.v1")],
        Some(vec![1]),
        options,
    )
    .unwrap();
    s.clear();
    assert!(s.current().state.is_none());
    assert!(s.read(0, 100).is_empty());
    let options = conditions(&s, "same-id");
    s.agent("replacement")
        .commit(vec![entry("agent.step.v1")], Some(vec![2]), options)
        .unwrap();
    assert_component(&s.state.as_ref().unwrap().author, "replacement");
    assert_eq!(s.state.as_ref().unwrap().version, "v2");
    assert_eq!(s.entries[0].seq, 2);
}

#[test]
fn retained_authors_are_not_inferred_from_kinds_or_payloads() {
    let mut s = Session::default();
    // Retained history may contain host.* kinds from before the reservation.
    // Neither the kind nor a payload claim may change the stored stamp.
    s.entries = vec![
        Entry {
            seq: 1,
            author: Author::Component("host".into()),
            at_ms: 0,
            kind: "host.stop.v1".into(),
            data: entry("ignored").data,
        },
        Entry {
            seq: 2,
            author: Author::Unknown,
            at_ms: 0,
            kind: "host.stop.v1".into(),
            data: entry("ignored").data,
        },
    ];
    s.state = Some(agent_test::session_store::session::State {
        value: entry("ignored").data,
        author: Author::Unknown,
        version: "retained".into(),
        through: JournalEnd::At(2),
    });
    let entries = s.read(0, 100);
    assert_component(&entries[0].author, "host");
    assert!(matches!(&entries[1].author, Author::Unknown));
    assert!(matches!(s.current().state.unwrap().author, Author::Unknown));
}

#[test]
fn commit_ids_are_scoped_by_writer_and_host_origins_share_a_writer() {
    let mut s = Session::default();
    let component_options = conditions(&s, "shared-id");
    let component_original = s
        .agent("host")
        .commit(
            vec![entry("agent.step.v1")],
            Some(vec![1]),
            component_options.clone(),
        )
        .unwrap();
    let options = conditions(&s, "shared-id");
    let original = s
        .host_write(
            HostOrigin::System,
            vec![entry("host.test-host.event.v1")],
            Some(vec![2]),
            options.clone(),
        )
        .unwrap();
    assert_eq!(s.entries.len(), 2);
    assert_host(&s.entries[1].author, HostOrigin::System);
    assert_eq!(s.current().state.unwrap().value, vec![2]);
    let component_retry = s
        .agent("host")
        .commit(vec![], Some(vec![9]), component_options)
        .unwrap();
    assert_eq!(
        format!("{component_retry:?}"),
        format!("{component_original:?}")
    );
    assert_eq!(s.current().state.unwrap().value, vec![2]);
    let retry = s
        .host_write(HostOrigin::Person, vec![], Some(vec![9]), options)
        .unwrap();
    assert_eq!(format!("{retry:?}"), format!("{original:?}"));
    assert_eq!(s.entries.len(), 2);
    assert_host(&s.current().state.unwrap().author, HostOrigin::System);
    let options = conditions(&s, "shared-id");
    s.agent("another-agent")
        .commit(vec![entry("agent.step.v1")], Some(vec![3]), options)
        .unwrap();
    assert_eq!(s.entries.len(), 3);
    assert_component(&s.current().state.unwrap().author, "another-agent");
}

#[test]
fn commit_id_limits_count_utf8_bytes_and_reject_atomically() {
    let mut s = Session::default();
    for id in ["x".to_string(), "x".repeat(128), "é".repeat(64)] {
        let options = conditions(&s, &id);
        s.agent("agent")
            .commit(vec![entry("agent.step.v1")], Some(vec![1]), options)
            .unwrap();
    }
    let before = format!("{:?} {:?}", s.current(), s.read(0, 100));
    for id in [String::new(), "x".repeat(129), "é".repeat(65)] {
        let options = conditions(&s, &id);
        let result =
            s.agent("agent")
                .commit(vec![entry("agent.step.v1")], Some(vec![2]), options.clone());
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
        let result = s.host_write(
            HostOrigin::System,
            vec![entry("host.test-host.event.v1")],
            Some(vec![3]),
            options,
        );
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
        assert_eq!(format!("{:?} {:?}", s.current(), s.read(0, 100)), before);
    }
}

#[test]
fn reserved_prefix_is_exact_and_case_sensitive() {
    let mut s = Session::default();
    for kind in ["hostile.event.v1", "Host.event.v1", "HOST.event.v1", "host"] {
        s.agent("agent")
            .commit(vec![entry(kind)], None, unconditional())
            .unwrap();
    }
    for kind in ["host.", "host.test-host.event.v1"] {
        assert!(matches!(
            s.agent("agent")
                .commit(vec![entry(kind)], None, unconditional()),
            Err(Error::InvalidArgument(_))
        ));
    }
    assert_eq!(s.entries.len(), 4);
}

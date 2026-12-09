# Peers: messages between agent sessions

Spawn lets a parent hand work to subagents and collect what they return.
Some work needs more than that: two subagents that each hold half of the answer
have to ask each other questions while they run.
The `mailbox` interface gives each session that holds the power a mailbox of its own,
so sessions in one part of a session tree can exchange plain-text messages during a run.

```mermaid
flowchart TD
    lead["Parent<br>(spawned both, gave each mailbox)"]
    web["Subagent web<br>(reads supplier sites)"]
    records["Subagent records<br>(reads contracts)"]
    lead -->|"spawn, powers: mailbox"| web
    lead -->|"spawn, powers: mailbox"| records
    web <-.->|"send, receive"| records
    web <-.->|"send, receive"| lead
    records <-.->|"send, receive"| lead
```

The implementer routes every message. There is no shared board and no model in the middle.
This page explains the model. [RATIONALE.md](RATIONALE.md) explains why the design is what it is,
[CONFORMANCE.md](CONFORMANCE.md) says what a host and an implementer must do,
and [the spawn pages](../spawn/README.md) cover the session tree this builds on.

## The model in one page

| Question | Answer |
| --- | --- |
| Who has a mailbox? | A session whose parent gave it `agent-power.mailbox` at `spawn`, and a root session whose host gave it the power. |
| Who can it message? | Its peers: its parent, its siblings (the other subagents of its parent), and its own subagents, each only if it holds the power too. |
| Who decides that? | The parent's code, when it spawns each subagent. A model chooses a recipient only from the peers `list-peers` returns. |
| Who says who sent a message? | The implementer, from the calling workload. A caller passes no sender, so it cannot claim to be another session. |
| What is a message? | Plain text, at most 4 KiB by default. No JSON envelope, no attachments, and no fields the sender fills in beyond the body. |
| How is it read? | `receive(after, max, wait)` returns the messages numbered above `after`, and waits up to `wait` when there are none. While it waits the session makes no model call. |
| What if the reader restarts? | It passes the last number it recorded, and gets every later message again. |
| What if a mailbox is full? | `send` fails at once with `inbox-full`. It never waits. |
| What can a message do? | Nothing but be read. It cannot approve, grant, or raise a budget. |
| What does stopping do? | Reads waiting in the stopped subtree end `stopping`, sends from or into it are refused, and its mailboxes are emptied. A person's "stop all" does this to the whole tree, the root included. |

## Peers are named relative to the caller

A `peer` is `parent`, `sibling(name)`, or `subagent(name)`.
The names are the ones a parent gave its subagents at `spawn`, so a session already knows its subagents's,
and learns its siblings' from `list-peers`.
There is no session id to guess and no address that means anything outside the caller's place in the tree:
the same `sibling("records")` names a different session for a caller under a different parent.

A session that is both a subagent and a parent has one mailbox for both sides.
`sender` tells them apart: `parent` and `sibling` came from above, `subagent` from below.

## Granting it

A parent lists `mailbox` in `spawn-request.powers`, as it lists `spawn` or `tool-loading`.
Three rules follow from the rules every power already has:

- A parent can give `mailbox` only if it holds `mailbox` itself.
  A root holds it only if its host gives it, so an operator who withholds it from a root
  withholds it from that root's whole tree.
- A subagent component that imports `mailbox` without being given the power is `invalid` at `spawn`.
- A subagent that holds the power through a session that lost it is revoked, as for any power.

One rule is new. A request with a `structured-only` output and the `mailbox` power is `invalid`.
`structured-only` exists so that text a subagent read never reaches anyone as text;
a mailbox would carry that text to every peer.

## Reading and waiting

Each mailbox numbers its messages from 1 in the order the implementer accepted them.
`receive(after, max, wait)` is a cursor read:

- Pass `after: 0` the first time, and afterwards the highest `seq` handled so far.
- Messages above `after` come back oldest first, at most `max` of them.
- With none to return, the call waits up to `wait` and then returns an empty list.
  The implementer caps `wait` (60 seconds by default), so a caller that wants to keep waiting calls again.

Passing `after` is also the acknowledgement. Messages up to it stop counting as unread,
and the implementer may drop them once the mailbox needs the room.
A message that was returned but not yet passed in `after` is returned again,
so a session whose instance restarted between reading a message and acting on it loses nothing.
A harness records the highest `seq` it has acted on wherever it records its other progress, usually the session journal.

A waiting `receive` is cheap. It makes no model call and takes no step of the run,
and the host tells its inference scheduler that the session is on hold,
so a scheduler that parks idle sessions can park this one.

## Forwarding

`forward(to, seq)` passes on a message the caller received, by its number.
The caller passes no text. The implementer copies the body it holds, sets the caller as `sender`,
and sets `forwarded` to who first wrote the message.
A recipient can therefore tell "my parent wrote this" from "my parent passed on what `sibling(web)` wrote",
and the forwarder cannot change which it is.
A session that wants to summarize or comment sends a message of its own.

`forwarded` names the first writer the way the reader would: as one of its peers when it has a name for it,
as `caller` when its own message came back, and as `outside` otherwise,
for example when a parent forwards what its own parent wrote.

## Limits

| Limit | Default | Hard maximum | What the caller sees |
| --- | --- | --- | --- |
| Body size | 4 KiB | 16 KiB | `too-large` with the limit |
| Unread messages per mailbox | 64 | 256 | `inbox-full` to the sender |
| Messages a session may send over its life, forwards included | 256 | | `over-limit` with the limit |
| `receive` wait | 60 seconds | | the call returns an empty list |

An operator can change a default, but never past a hard maximum.

Reading a message costs the reader prompt tokens like any other text in its context,
and those count against its own token budget and every ancestor's, as all its model calls do.
There is no separate message budget to exhaust or to raise.

## What a message is not

A message is data its sender wrote. The implementer vouches for where it came from and nothing else.

- It is not an instruction from the host, the parent, or a person, whatever it says and whoever sent it.
  A parent's message to a subagent has no more standing than a sibling's.
- It is not an approval. Approvals come from a grantor at the host's own gates, never from a session in the tree.
- It grants nothing: no power, no reach, no tool, and no budget.
- It is not checked. A body can carry anything its sender read, including text written to mislead a model.
  Nothing here blocks prompt injection. Giving two subagents different reach limits what a subagent that read
  hostile content can touch directly; a mailbox between them is a path that content can travel,
  so give `mailbox` only to subagents that need to talk.

## Model-facing tools

Most harnesses need do nothing. A host offers the model four tools in a session that holds the power,
as it offers `find_tools` and `load_tools`: `list_peers`, `send_to_peer`, `forward_to_peer`, and `receive_from_peers`.
They are adapters over this interface, made on the agent's behalf, and can do nothing the interface would refuse.
[CONFORMANCE.md](CONFORMANCE.md#10-model-facing-adapters) gives their shapes.

A harness that manages messages in code imports the interface instead:

```wit
package acme:researcher@1.0.0;

world researcher {
    include cosmonic:agent/runnable-agent@0.4.6;

    import cosmonic:agent/session-tree@0.4.6;
    import cosmonic:agent/mailbox@0.4.6;
}
```

## Not in this version

- **Broadcast.** A sender names one recipient. A broadcast can be added as a new function without breaking anyone.
- **Groups narrower than a parent's subagents.** Every subagent of one parent that holds the power can message every other.
  Teams that should not reach each other get a parent each.
- **Messages across trees, namespaces, or hosts.** A tree lives in one namespace, and peers never leave it.
- **Durable mailboxes.** On one machine a mailbox lives as long as the implementer's process;
  see [CONFORMANCE.md](CONFORMANCE.md#1-profile).
- **Attachments, structured bodies, topics, and reply threading.**

## Using the unstable feature

**Status: unstable.** `mailbox` is part of `cosmonic:agent` 0.4.6, behind the `agent-swarm` feature.
`agent-swarm` needs `agent-spawn`, and `agent-spawn` needs `agent-run`, `agent-session-status`, and `agent-tool-loading`,
because its types use theirs. The five together are the smallest set that resolves:
for wit-bindgen, `features: ["agent-run", "agent-session-status", "agent-tool-loading", "agent-spawn", "agent-swarm"]`.
The interface is named for what it gives a session, a mailbox; "swarm" is the name of what you build with it and `spawn`.
It may change in any patch release, so pin the exact version.

| File | Contents |
| --- | --- |
| [`session-mailbox.wit`](../../session-mailbox.wit) | `mailbox` |
| [`spawn.wit`](../../spawn.wit) | `agent-power.mailbox` |

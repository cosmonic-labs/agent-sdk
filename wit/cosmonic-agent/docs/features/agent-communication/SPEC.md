# Agent communication: specification

The design of `mailbox`, and the reason for each decision in it:
its shape, where it departs from the WIT design guidance, what was considered and not adopted, what is still open, and what this version leaves out.
[README.md](README.md) explains the model and [CONFORMANCE.md](CONFORMANCE.md) says what must hold.
Section numbers cited as "spawn" refer to [the subagents specification](../subagents/SPEC.md).

## 1. Shape

### 1.1 A mailbox the implementer routes

Subagents that depend on each other's findings need to exchange messages more than once while they run.
A parent can relay between runs with `send` and `wait`, and that remains the right tool for a pipeline.
It costs a run per exchange and replays what came before into every new run, which grows with every hop.
A mailbox lets a long-lived subagent ask a question and wait for the answer inside one run.

The implementer routes every message, because routing is where identity and limits are enforced.
A shared board that every session reads and writes would need its own access rules and offers nothing a mailbox does not,
and a model deciding where each message goes adds a model call to every delivery without a decision to make:
the sender already knows whom it is asking.

### 1.2 One interface, one power

"The caller may exchange messages with its peers" is one grant, so it is one interface and one `agent-power` case,
as each other power is (spawn 2.2).
Sending and receiving are not split into two interfaces. That is a deliberate exception to the usual rule; section 2.6 gives the reasons.

### 1.3 The power is an `agent-power` case

A subagent may import a `cosmonic:agent` interface only through `spawn-request.powers` (spawn conformance 3.12),
and each power names one interface.
`mailbox` follows that rule exactly, so it inherits what the rule already gives:
a parent passes on only what it holds, an operator who withholds the power from a root withholds it from the tree,
an import the request does not cover is `invalid`, and a narrowing above revokes below.

`agent-power.other("mailbox")` was not used. `other` is for a power the package version does not name;
this version names it, and a typed case is checked by the compiler instead of by a string comparison.
A separate `spawn-request` field was not used either: it would be a second way to hand a subagent a `cosmonic:agent` interface,
outside the rules above, and it carries nothing the power does not until groups need a label (3.2).

### 1.4 Peers are relative, not addressed by id

A `peer` is `parent`, `sibling(name)`, or `subagent(name)`.
A caller cannot name a session that is not its peer, because no value of the type does;
there is no id to guess, replay, or leak.
It is the same reasoning that prefers a labeled import to a key parameter:
the reference means something only in the place it was given.
The set is dynamic, since subagents are spawned at run time, so it is a parameter and not a set of labeled imports.

### 1.5 The mailbox is not named

Like `session` and `run`, the interface names no session and no mailbox.
The implementer binds the caller's own, so a caller cannot read another session's messages by passing its address.

### 1.6 Plain text

A body is a string. A structured envelope that a model must encode correctly on every message is a steady source of
malformed messages, and the fields a recipient can rely on (who sent it, who first wrote it, its order)
are the implementer's to stamp, not the sender's to fill in.
A harness that wants structure puts it in the text and validates it as untrusted input.

### 1.7 A blocking read with a cursor

`receive` waits, with a `wait` the caller must pass and the implementer caps.
Without a blocking read, a session that expects an answer spends model calls on turns that do nothing but wait.
With an unbounded one, two sessions waiting on each other hang until a budget stops them.
A capped wait returns control to the harness, which can count empty waits and give up.

The cursor makes reads repeatable. An agent instance can be replaced mid-run,
and a message handed to the instance that disappeared would otherwise be lost.
Acknowledging through `after` on the next call adds no function and no second round trip.

### 1.8 `send` never waits

A send to a full mailbox fails with `mailbox-full`.
If it waited, two sessions sending to each other's full mailboxes would deadlock,
and a slow reader would hold its senders' runs open.
The sender's harness decides whether to retry, do other work, or stop.

### 1.9 Forward by reference

`forward` takes the number of a received message, not text and not a claimed origin.
The implementer holds the body and knows who wrote it, so `forwarded` is as trustworthy as `sender`.
A convention in the body ("via parent") would be the sender's claim, and a recipient could not tell it from a forgery.

### 1.10 Each function has its error, typed

`send` and `forward` share an error, and `receive` and `list-peers` each have their own, each ending in `other(option<string>)` (spawn 3.7, 3.24).
`disabled` says the caller holds no mailbox now, not that it never will: a spent budget can be raised.
`unknown-recipient` carries the peers that can be messaged, so a model that named the wrong one can correct itself in one step.
`too-large` and `over-limit` carry their limits for the same reason.

## 2. Where this departs from the WIT design guidance

### 2.1 Identity is ambient

As for spawn (spawn 4.1), the caller's identity is the calling workload, component, and session,
not an argument. A sender that named itself could name anyone.
A test double can still export `mailbox`, and the text speaks of the implementer and the caller.

### 2.2 Receiving is an import, not an exported handler

The guidance prefers that what starts a component's work be an export.
An agent's work is started by `run`, and stays so: a message starts no run.
A read during a run has to reach the loop that is running, in the instance that is running it,
and an exported handler would be a second entry point into a session that takes one run at a time.
Adding a function to an interface a guest exports is also breaking; adding one to an interface the implementer serves is not.

### 2.3 A call, not a stream

A `stream<message>` would be the usual way to deliver many items.
A bounded call was chosen because the wait must be a bracketed interval the host can report as a hold,
because the cursor has to be acknowledged at a call boundary,
and because the model-facing tool is one call with one result.

### 2.4 A number, not a resource

A received message could be a resource that `forward` consumes, which the type system would make unforgeable.
A number was chosen because it has to survive the instance that read it and be written into a journal and a tool call.
The implementer checks the number against the caller's own mailbox, which gives the same guarantee.

### 2.5 `duration`, from a file that sorts late

`wait` is a `wasi:clocks` `duration`, as the guidance asks.
The file is named `session-mailbox.wit` and not `mailbox.wit` because the current tooling gates a type used from another package
by the first reference to it in file-name order, so a file behind a later feature has to sort after the files of the features it needs.

### 2.6 One interface for sending and receiving

The guidance says to split an interface by independently grantable power, and names consumer and producer as a pair to split.
`wasi:messaging` and most queue interfaces do. `mailbox` keeps `send`, `forward`, and `receive` together, on purpose, for four reasons.

- **There is one grant.** A parent gives a subagent `agent-power.mailbox` or it does not; nothing in `spawn` can give half of it.
  Two interfaces under one power would let a world claim a narrower grant than anyone can make, and a split is honest only with two powers.
- **Two powers would not be independent.** `forward` reads the caller's mailbox and writes to another, so it needs both.
  `list-peers` belongs to both. The sending side would carry three of the four functions and the receiving side would still need the fourth.
- **A conversation needs both directions.** The reason for this interface over `spawn`'s runs and outcomes is that two sessions ask and answer during one run.
  A session that only reports is served by its run's outcome, and one that only takes direction by its runs' messages; both exist without a mailbox.
- **The split would not buy the isolation it suggests.** The risk a parent weighs is hostile text travelling from a subagent that read it to a subagent with more reach.
  Receive-only on the reader would not stop that, and send-only on the reader is exactly the dangerous direction.
  What limits it is who is a peer of whom, which the tree decides, not the direction of a grant.

The cost is that a component which only sends still imports `receive`, and a reviewer reading its world cannot tell that it never reads.
If one-way roles appear in practice, the split is two interfaces, one for sending and one for receiving, each with its own power,
and `forward` moves to whichever a session needs both to hold.

## 3. Considered and not adopted

### 3.1 Broadcast

A message to every peer multiplies cost by the group size and makes one confused session everyone's problem.
A broadcast function can be added later without breaking anyone.

### 3.2 Groups narrower than a parent's subagents

A label on each subagent would let one parent keep teams apart.
Today the tree does that: a team that should not reach another gets its own parent,
and with it its own budget and its own stop.
The cost is that parents holding the power can message each other.
If that proves too broad, a label that narrows a subagent's siblings can be added beside the power, which stays the grant.

### 3.3 A retry key on `send`

`spawn` and `subagent.send` are idempotent on a name, because they cross machines and start work.
On one machine a lost answer to `send` is rare and a duplicate message is cheap, so this version has none.
Delivery across machines will need one.

### 3.4 Topics, reply threading, and attachments

Each is a field a sender would have to fill in correctly.
None changes what the implementer can guarantee, and all can be written in the text.

### 3.5 Session ids in messages

The implementer knows both ends of every message by session id and records them for audit.
A recipient needs only a name it can reply to, so it gets nothing more.

### 3.6 A message that starts a run

Delivery to an idle session would then spend its budget on a sibling's say-so.
A parent that wants an idle subagent to act sends it a run.

## 4. Still open

- **Across machines.** Durable mailboxes, delivery between hosts, and a retry key.
- **Quiescence.** Telling a parent that every subagent is waiting on another, so it can stop a stuck team early.
- **A message log for people.** The audit record is specified; showing messages on a session tree is the host's to design.

## 5. Not in this version

What this version leaves out. Sections 1.6 and 3 give the reasons where one is recorded, and section 4 lists what may come later.

- **Broadcast.** A sender names one recipient. A broadcast can be added as a new function without breaking anyone.
- **Groups narrower than a parent's subagents.** Every subagent of one parent that holds the power can message every other.
  Teams that should not reach each other get a parent each.
- **Messages across trees, namespaces, or hosts.** A tree lives in one namespace, and peers never leave it.
- **Durable mailboxes.** On one machine a mailbox lives as long as the implementer's process;
  see [CONFORMANCE.md](CONFORMANCE.md#1-profile).
- **Attachments, structured bodies, topics, and reply threading.**

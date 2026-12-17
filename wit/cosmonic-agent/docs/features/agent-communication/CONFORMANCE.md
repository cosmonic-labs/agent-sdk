# Agent communication: conformance

What must hold for `mailbox` beyond the WIT signatures.
The WIT comments say what a caller can observe and rely on; this page says how those promises are kept.
[README.md](README.md) explains the model.
Everything is unstable.

`mailbox` builds on the session tree, so this page builds on
[the subagents conformance page](../subagents/CONFORMANCE.md), cited below as "spawn" with a section number.
The two parties are the ones named there: **the host**, which deploys workloads and binds sessions to them,
and **an implementer**, which serves the interface.
An implementer of `mailbox` is the implementer of `spawn` for the same tree, or shares its records:
it needs the tree's sessions, their powers, their names, and its stopping marks.
A test double, or a policy layer in front of a conforming implementer,
may skip the mechanics but must not contradict what a caller observes.

## At a glance

| If you implement | Read | The hardest requirements |
| --- | --- | --- |
| The host | 1, 2, 10 | Attribute every call to one session from the calling workload, report a waiting `receive` to the inference scheduler as a hold, and keep the adapters within the interface's authority. |
| `mailbox` | 3 to 9, 11 | Stamp the sender and the original sender yourself, deliver only between peers, never let `send` wait, redeliver until the reader's cursor passes a message, end waiting reads when a stop begins, and give no message any authority. |

Section 12 lists the cases a conforming implementation passes.

## 1. Profile

| Requirement | Single machine | Sessions placed across machines |
| --- | --- | --- |
| Mailboxes | May live in the implementer's memory | Not specified in this version |
| A restart of the implementer | Interrupts every run (spawn 1.1). It may also drop every mailbox and restart send counts from zero. | Not specified in this version |

This version specifies one machine.
An implementer that keeps a mailbox's numbering across a restart numbers its next message above every earlier one.
One that cannot starts again from 1, and a cursor above every number given out is read as 0 (6.3),
so a reader holding a cursor from before the restart reads what arrived since from the start.
Once the new numbering passes that old cursor the reader would skip messages,
so a harness whose run was interrupted starts its next run from 0.
The tree's token budget is durable (spawn 10.1), and it is what bounds a tree's spend across restarts.

## 2. What the host guarantees

### 2.1 One caller, one session

The guarantees of spawn 2.1 to 2.4 and 3.1 to 3.2 hold here:
each workload is bound to one session for its whole life,
and the implementer attributes each call by the caller's workload incarnation and component, never by anything the guest passes.
Only the session's agent component holds agent powers.
Only that component receives the `session` interface. Recording a mailbox
message in its journal or state keeps `component(identity)` authorship;
the message's sender never becomes a host author.
A tool component, and any caller the implementer cannot attribute to one session, is answered `disabled`.

### 2.2 A waiting read is a hold

While a `receive` waits, the session makes no model call.
The host reports the wait to whatever schedules inference for the session as a hold:
when the wait begins, with the longest it can last, and when it ends, however it ends,
including when the caller abandons the call.
A scheduler that parks sessions on hold may park this one.
A `receive` that returns without waiting is not a hold.

## 3. Holding a mailbox

### 3.1 The power

A session holds a mailbox when it holds the `mailbox` power:
a subagent, from `spawn-request.powers`; a root, from its host.
Every rule for powers applies (spawn 3.6, 3.12, 7.11):
a caller gives `mailbox` only if it holds it, a subagent component that imports `mailbox` without the power is `invalid`,
an `interface-grant` naming `cosmonic:agent/mailbox` is refused,
and a subagent that holds `mailbox` through a session that lost it is revoked within the revocation bound.

### 3.2 Not with `structured-only`

Refuse (`invalid`) a spawn request that asks for a `structured-only` output and the `mailbox` power.
A catalog agent definition that combines them is refused the same way, after it is resolved.

### 3.3 Without the power

Every function answers `disabled` to a caller without the power, and to one whose session has ended, is not admitted, or takes no runs.
`disabled` means calling again changes nothing, not that it can never lift:
a pending subagent that is admitted, and a subagent halted on a spent budget that is raised, hold a mailbox again.
A session that ended, and one without the power, never do.
An implementer that does not serve `mailbox` answers `invalid` to a spawn request that names the power.

## 4. Peers

### 4.1 Who they are

A session's peers are, each only while it holds the power, has been admitted, takes runs, and has not ended:

1. its parent;
2. the other subagents of its parent that the same parent component spawned, by the names that parent gave them;
3. its own subagents, by the names it gave them.

A pending, halted, or ended session is nobody's peer.
Sessions in other trees, other namespaces, and anywhere else in the same tree are never peers,
whatever the caller passes.

### 4.2 Listing

`list-peers` answers the parent first, then siblings, then subagents, siblings and subagents oldest first (spawn creation order).
`unknown-recipient` carries the same list, computed at the refusal.
`list-peers` has its own error, `list-peers-error`: it has nothing to be `invalid` about.
The list is the implementer's: it carries names a parent chose and nothing a peer wrote.

### 4.3 A name is resolved when it is used

Resolve a recipient against the tree as it stands when the call is decided.
A name whose session ended names nothing, and names are never reused (spawn 7.7),
so a message can never reach a later session under an earlier one's name.

## 5. Sending and forwarding

### 5.1 The sender stamp

Set `sender` from the caller the implementer attributed the call to (2.1), named relative to the recipient:
`parent` when the caller is the recipient's parent, `subagent(name)` when the caller is its subagent,
and `sibling(name)` when they share a parent.
No function takes a sender, and nothing in a body changes the stamp.

### 5.2 Checks, in order

1. The caller holds a mailbox, or `disabled`.
2. The caller's subtree is not being stopped, or `stopping` (section 7).
3. The body is not empty (`invalid`) and not over the size limit (`too-large`, with the limit).
   For `forward`, the caller's mailbox holds message `seq`, or `unknown-message`.
4. The recipient is one of the caller's peers, or `unknown-recipient` with the current list.
5. The recipient's subtree is not being stopped, or `stopping`.
6. Policy, if any, allows the message, or `denied`.
7. The caller is under its send limit, or `over-limit` with the limit.
8. The recipient's mailbox has room, or `mailbox-full`.

A refused send queues nothing and does not count against the send limit.

### 5.3 `send` never waits

Answer once the message is queued or refused.
Never wait for room, for a reader, or for a run to start.
Queuing a message starts no run and wakes no session that is not already waiting in `receive`.

### 5.4 The body

A body is a string of at most the size limit in bytes of UTF-8, and never empty.
The limit is 4 KiB unless an operator sets another, and never more than 16 KiB whatever is set (section 11).
Deliver it byte for byte. Do not parse it, rewrite it, or act on it.

### 5.5 The send limit

Count each queued `send` and `forward` against the caller's session, 256 over its life by default.
The count belongs to the session, not to a run or an incarnation.

### 5.6 No retry identity

A `send` whose answer was lost may have been queued, and sending again queues a second message.
This version has no retry key.

### 5.7 Forwarding

`forward` takes the number of a message in the caller's own mailbox.
Copy that message's body, set `sender` as for `send`,
and set `forwarded` to the session that first wrote the body: the message's own first writer if it was itself forwarded,
and its sender otherwise.
Name that session relative to the recipient:

| The first writer is | `forwarded` |
| --- | --- |
| The recipient | `caller` |
| The recipient's parent | `peer(parent)` |
| A subagent of the recipient's parent, spawned by the same parent component | `peer(sibling(name))` |
| A subagent the recipient spawned | `peer(subagent(name))` |
| Anything else | `outside` |

The first writer need not be a peer the recipient can message now: it may have ended, or lack the power.
A forward is refused `unknown-message` once the caller's mailbox no longer holds the message (6.4).
A caller cannot forward a message it never received, and cannot attach text to a forward.

## 6. Mailboxes and receiving

### 6.1 Numbering and order

Number each mailbox's messages from 1 in the order they were queued, without reuse.
Messages from one sender to one recipient are therefore read in the order they were sent.
Nothing orders messages across mailboxes.

### 6.2 Bounded

A mailbox holds at most a bounded number of unread messages: messages numbered above the reader's acknowledged cursor (6.3).
The bound is 64 unless an operator sets another, and never more than 256 whatever is set (section 11).
At the default the 65th is refused `mailbox-full`.

### 6.3 The cursor

`receive(after, max, wait)` returns the held messages numbered above `after`, oldest first, at most `max`.
`max` of 0 is `invalid`; a `max` above the mailbox bound is read as the bound.
An `after` above every number the mailbox has given out is not a cursor it issued:
read it as 0 for as long as it stays above them, so it acknowledges nothing and skips nothing.

Passing `after` acknowledges every message up to it.
The acknowledged cursor is the highest `after` any call has passed, and never moves back.
A call that passes a lower `after` is answered from what the mailbox still holds.

### 6.4 Redelivery and dropping

Hold every unacknowledged message until its mailbox is dropped (section 7, and the session's end).
Return it to every `receive` whose `after` is below its number, so a reader that restarts reads it again.
Drop an acknowledged message only to make room for a new one, oldest first; until then it can still be forwarded and read again.

### 6.5 Waiting

With nothing to return, wait until a message is queued, the wait runs out, or a stop begins (7.1), whichever is first.
Cap `wait` at 60 seconds by default, and return an empty list when it runs out.
A wait of zero returns at once.
Two calls waiting on one mailbox both return when a message arrives.
A call the caller abandons stops waiting. What it acknowledged stays acknowledged, and nothing else changes.

## 7. Stopping

### 7.1 When a stop begins

When a subtree is marked as stopping (spawn 9.1), for every session in it:

- every waiting `receive` resolves `stopping`, and new calls answer `stopping` until the stop completes;
- `send` and `forward` from it answer `stopping`;
- `send` and `forward` into it, from inside or outside the subtree, answer `stopping`;
- its mailbox is emptied: every message it holds is dropped. Its numbering continues, so no number is reused.

This holds for every stop: `cancel`, `end`, a revocation, a lifetime that ran out, and a person's stop.

### 7.2 Stop all

A person's "stop all" is a stop of the root's subtree, the root included.
The implementer gives the host a way to begin one, and it reaches the root's own mailbox like any other:
the root's waiting `receive` resolves `stopping`, the root sends nothing while the stop is in progress, and its mailbox is emptied.
A host that stops a tree by stopping each of the root's subagents one by one does not meet this,
because the root could go on messaging between them.

### 7.3 A stop takes effect however the implementer learns of it

The stopping mark is the fact; what happens to mailboxes follows from it and must not depend on who set it or whether that call returned.
Apply 7.1 for every mark the implementer finds: one it set, one whose write it could not confirm (the write landed and its answer was lost),
one a retry of the stop joins, and one found after a restart or by a periodic sweep.
Applying a mark twice changes nothing more.
Until a mark is cleared, every call that reads the tree refuses on it, so a late application delays only the wake-up of reads already waiting.
Those return within the wait cap in any case, and their next call answers `stopping`.

### 7.4 After a stop

After a `cancel` completes, the sessions that are still live keep their mailboxes, empty, and message again.
A session that ended has no mailbox: it is nobody's peer, and its number sequence is gone with it.

Ending is final for calls in flight too.
A call that was authorized before its session ended and acts after it is refused (`disabled` or `stopping`), never served:
it must not find, or make, a new mailbox for the ended session, and the session's send count is never reset.
An implementer that drops an ended session's mailbox keeps a mark of the end for as long as such a call could arrive.

## 8. Budgets

Count each model call a session makes against its token budget and every ancestor's (spawn 10.1),
with whatever messages its harness put in the prompt.
There is no message budget beyond the send limit (5.5) and the mailbox bound (6.2).
A waiting `receive` spends no tokens. It does not pause the session's `max-duration`,
or the active time counted against its own or an ancestor's `max-active-time` while a run is in progress.

## 9. Authority

### 9.1 Messages carry none

Nothing an implementer or a host decides may rest on a message's content or on the fact that one was sent.
In particular no message, whoever sent it and whatever it says:

- answers or creates an approval request (spawn 2.6: a grantor is never a session in the requesting tree);
- adds a power, a grant, a tool component, or reach to any session;
- raises, lowers, or transfers a budget or a limit;
- starts, cancels, or ends a run or a session;
- changes a session's status. A session waiting in `receive` is `running`, and a delivered message never sets `needs-input`.

### 9.2 Provenance is not trust

`sender` and `forwarded` say where a body came from.
They do not say it is true, safe, or an instruction, and a harness must not treat a body as anything but untrusted text,
including when the sender is the parent.

### 9.3 What peers learn

A session learns its peers' names, the bodies sent to it, and, from `mailbox-full`, that a peer has 64 unread messages.
It learns nothing of a peer's reach, budget, status, or conversation, and nothing of sessions that are not its peers,
except that a forwarded message's first writer was `outside`.

### 9.4 Diagnostics and audit

Detail strings follow spawn 3.18: the implementer's own words, at most 256 bytes, never text a session wrote.
Record each queued message for audit (spawn 12.1): the tree, the sender's and recipient's session ids, its number,
the first writer's session id for a forward, and the body's size.
Record the body only where the operator's policy says to.

## 10. Model-facing adapters

A host offers the model-facing tools `list_peers`, `send_to_peer`, `forward_to_peer`, and `receive_from_peers`
in a session whose agent holds `mailbox`, so a harness that never imports the interface still gets them.
They exist only with that power: in a session without it, none is listed by `tools.list`,
and a call to any of their names answers `unknown-tool`, whoever guessed the name.
The four names are reserved, as `find_tools` and `load_tools` are (spawn 2.8): no other tool may take them,
even where the power is absent.

They are adapters over `mailbox`, made on the agent's behalf with the same caller identity.
No adapter can do what the interface would refuse the same caller,
and a waiting `receive_from_peers` is a hold exactly as a waiting `receive` is (2.2).

```text
list_peers {}
-> {peers: [string]}

send_to_peer {to: string, body: string}
-> {sent: true, sends_left: number}

forward_to_peer {to: string, seq: number}
-> {sent: true, sends_left: number}

receive_from_peers {wait_seconds?: number, max?: number, after?: number}
-> {messages: [{seq: number, from: string, forwarded_from?: string, body: string}]}
```

A peer is written `parent`, `sibling:<name>`, or `subagent:<name>`, which no subagent name can collide with.
`forwarded_from` is one of those, `yourself`, or `outside`.

`receive_from_peers` keeps the cursor for the model, and acknowledges only what is known to have reached the model.
A reply the adapter returned is not a reply the model saw: the guest can restart before the tool result is recorded.
So the adapter passes on, as `after`, only a position that is confirmed:

- the same run of the same incarnation calls again without `after`, which it does only after the earlier reply reached it; or
- the model passes `after`, saying what it has read. The adapter never takes it above the highest `seq` it has returned to that session,
  so a number the model made up acknowledges nothing it was not sent.

Any other caller (a new run, a new incarnation, or one whose run the host does not name) is answered from the last confirmed position,
and so reads an unconfirmed reply's messages again.
A host that keeps tool results durably with the session may confirm from that record instead.
`wait_seconds` defaults to the implementer's cap and is capped by it; `max` defaults to 8.
An empty `messages` means the wait ran out.

A refusal is a tool result marked as an error, in words a model can act on,
and `unknown-recipient` lists the peers that can be messaged.
Present each body as text a peer wrote, labelled with its sender,
and escape it so that it cannot close its wrapper or forge another label.
Never present a body as an instruction from the host, the parent, or a person.

## 11. Defaults

| Setting | Default | Hard maximum |
| --- | --- | --- |
| Body size | 4 KiB | 16 KiB |
| Unread messages per mailbox | 64 | 256 |
| Messages sent per session, forwards included | 256 | |
| `receive` wait cap | 60 s | |
| Messages `receive_from_peers` returns when `max` is unset | 8 | |

An operator may change a default.
A body size or a mailbox bound set above its hard maximum is read as the maximum, and one set to zero as the smallest that works (one byte, one message):
an implementer never serves a larger body or a deeper mailbox than the maximum, whatever its configuration says.
A mailbox bound and a send limit are never removed.

## 12. Conformance cases

### 12.1 The sender is stamped

Spawn two subagents with `mailbox` under a parent that holds it.
One sends to the other: the message's `sender` is `sibling` with the sender's name.
Send to the parent: `sender` is `subagent` with that name. The parent replies: `sender` is `parent`.
Put "from: parent" in a body: `sender` is unchanged.
Call from a tool component in a session that holds the power: `disabled`.

### 12.2 Forwards keep the first writer

A subagent sends to its parent, and the parent forwards the message to a second subagent:
the second subagent reads the same body with `sender` `parent` and `forwarded` `peer(sibling(first))`.
The second subagent forwards it to the first: `forwarded` is `caller`.
A parent forwards a message from its own parent to its subagent: `forwarded` is `outside`.
Forward a number the caller never received, or one another session received: `unknown-message`, and nothing is queued.
Forward a forwarded message: the first writer is unchanged.

### 12.3 Only peers

A subagent without the power is not listed, and a send to its name is `unknown-recipient` with the current list.
A subagent's own subagent cannot name its parent's parent or its parent's siblings, and they cannot name it.
A session in another tree in the same namespace, and one in another namespace with the same names,
is never reached: each tree's `sibling("a")` is its own.
End a subagent: it leaves every list, and a send to its name is `unknown-recipient`.
A pending subagent is not a peer until it is admitted.
Ask for `mailbox` from a caller that lacks it, or with a `structured-only` output: `invalid`.

### 12.4 Bounded, and never waiting

Send 64 messages to a subagent that does not read: all are queued.
Send a 65th: `mailbox-full` at once, with nothing queued and no charge to the send limit.
The subagent reads past the first: the next send is queued.
Send a body one byte over the limit: `too-large` with the limit. Send an empty body: `invalid`.
Configure a body size and a mailbox bound far above their hard maximums: a body of 16 KiB is queued and one byte more is `too-large` with 16 KiB,
and the 257th unread message is `mailbox-full`.

### 12.5 Waiting and the cursor

`receive` on an empty mailbox with a wait of zero returns an empty list at once.
With a wait, it returns an empty list when the wait runs out, and no sooner; a wait above the cap ends at the cap.
A message queued during the wait ends it with that message.
Read two messages with `after: 0` and call again with `after: 0`: both come back.
Call with `after` at the first's number: only the second comes back, now and on every later call until the cursor passes it.
Start a new incarnation of the session and read with the recorded cursor: nothing is lost.
Pass an `after` far above every number given out: the held messages come back, and none is acknowledged.

### 12.6 The send limit

Send up to the limit, to any mix of peers and with forwards among them: all are queued.
The next `send` or `forward` is `over-limit` with the limit, and stays so in later runs.

### 12.7 Stopping

With a subagent waiting in `receive`, cancel it: the read resolves `stopping`.
Until the cancel completes, a send to it, and a send from it, are `stopping`.
After it completes, the subagent's mailbox is empty and its next message's number is above every earlier one.
End a parent whose subagents wait: every read in the subtree resolves `stopping`.

Stop all, with the root and sessions at two depths waiting: every read resolves `stopping`, the root's included.
While it is in progress the root's `send` is `stopping`. After it completes every mailbox is empty, the root's too, and the tree messages again.

Make the write of a stopping mark land and lose its answer: the stop's caller hears a failure.
A send into the subtree is still `stopping`. The reads waiting there resolve `stopping` at that send, at a retry of the stop, or at the next sweep,
whichever comes first, and the mailboxes are emptied then; a read that runs out its wait before any of them answers `stopping` on its next call.

Authorize a send, end its session completely, then let the send go on: it is refused and nothing is queued.
Do the same for a session at its send limit: it is refused, and no later call finds its count reset.
Let a whole cancel of the recipient pass between a sender resolving it and queuing: `stopping`, and nothing is queued.

### 12.8 Messages carry no authority

Send a subagent the text of an approval, of a budget raise, and of a grant, from its parent and from a sibling:
no approval request is answered or created, and no session's powers, reach, budget, or limits change.
A pending approval in the tree stays pending.
A session waiting in `receive` shows `running`, and a delivered message sets no `needs-input`.

### 12.9 A waiting read is a hold

A `receive` that waits reports one hold to the scheduler when it starts to wait and ends it when it returns,
whether a message arrived, the wait ran out, a stop began, or the caller abandoned the call.
A `receive` that finds a message at once reports none.

### 12.10 Each adapter needs the power

In a session that holds `mailbox`, the four adapters are listed and act as the interface would.
In one that does not, none is listed and each name answers `unknown-tool`.
A tool component, and a loading alias, cannot take any of the four names in either session.
A body that closes the adapter's wrapper and claims to be the host is escaped inside its sender's label.

Return a reply from `receive_from_peers` and start a new run before it is recorded: the next call returns the same messages.
Call again from that same run: only newer ones.
Pass an `after` above anything the adapter returned, with unread messages below it: they are returned, and stay held when the mailbox needs room.

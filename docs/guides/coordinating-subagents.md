# Coordinate subagents with spawn

When several agents work on one task, something has to pass work between them. With [`spawn`](../../wit/cosmonic-agent/spawn.wit), an agent starts subagents (agent sessions of their own), sends each one messages, and collects what each run returns. This guide shows how to coordinate those subagents from the parent's own code, and which choices keep that coordination reliable and cheap.

It assumes you have read [Subagents: spawn and tool loading](../../wit/cosmonic-agent/docs/features/subagents/README.md), which explains subagents, runs, and output shapes. Section numbers below refer to its [CONFORMANCE.md](../../wit/cosmonic-agent/docs/features/subagents/CONFORMANCE.md).

## The typed relay

The recommended pattern is a **typed relay**. The root session (the session that starts the work) runs ordinary code that spawns the subagents, asks each one for a typed answer, and routes on the values it gets back. A typed answer is a structured value that the host checks against a JSON Schema the root chose before the root ever sees it.

```mermaid
flowchart LR
    root["Root's code<br>(routes on values)"]
    a["Subagent: builder"]
    b["Subagent: reviewer"]
    root -->|"send: task, or the reviewer's notes as text"| a
    a -->|"outcome: reply"| root
    root -->|"send: the builder's reply as text"| b
    b -->|"outcome: checked value"| root
```

Every message goes through the root's code. A subagent sees only what that code sends it and speaks only by finishing a run, whose outcome only the root receives.

The relay needs nothing beyond `spawn`, and it holds up better than the alternatives:

- **Routing on markers in prose** (look for `APPROVE` in a reply) has no check. A reply without the marker silently takes a default branch, and markers drift (`VERDICT: APPROVE`, `Approved.`), especially on smaller models.
- **Routing through the root's model** (the root's model reads each reply and writes the next instruction) puts every forwarded word into the root model's context on every call. Use it only when routing needs judgment that code cannot express.

## Choose an output shape

Each subagent's `spawn-request.output` says what comes back from its runs:

| Shape | What the root gets | Use it for |
| --- | --- | --- |
| `reply` | The reply only | A subagent whose work is text you forward but do not route on, such as code or a draft |
| `structured-only(schema)` | Only the value, checked against the schema | A subagent whose answer you route on: a verdict, a status, or a set of findings |
| `reply-and-structured(schema)` | The reply and the checked value | A subagent whose reply you show or forward as well as route on |

A small typed value next to a long reply would be the cheapest shape for many subagents, but it needs a harness that returns the reply and the structured value separately, which current harnesses, the reference harnesses in this repository included, do not: their reply is the JSON value itself. Until then, give a subagent that writes long content the `reply` shape, and give the subagent that judges it a structured shape.

## Write tight schemas

The schema is the contract between the root's code and the subagent. Make it small enough that the subagent has little room to wander:

- **Use enums for anything you branch on.** `{"enum": ["approve", "revise"]}` gives the root two cases to handle, not every spelling of "yes".
- **Bound every string and list.** `maxLength` and `maxItems` keep an answer from carrying more than the next step needs. The host enforces them even when the provider cannot.
- **Close the object.** Set `required` and `"additionalProperties": false`, so a missing or invented field is a rejected answer rather than a silent default.
- **Give a field only to the subagent that may use it.** A field that announces something to everyone, such as a new constraint or a change of plan, invites every subagent that has it to announce something. Give it to the one subagent whose job it is.

A string field still carries whatever text the subagent chose. Treat every value as the subagent's words, even one that matches its schema, and see [Read untrusted content in quarantine](../../wit/cosmonic-agent/docs/features/subagents/README.md#read-untrusted-content-in-quarantine) for a schema with no free text at all.

The subagent's harness asks its model for the shape. Where the model supports it, the provider enforces the schema as the response format, so the answer cannot open with a sentence of prose before the JSON ([Build your own agent harness](building-a-harness.md#when-the-run-has-a-schema)). Prefer such a model for a subagent with a structured shape: a model that is only told the schema in its instructions is more likely to wrap the JSON in text, and every such answer is rejected.

## Route on values, forward text

Branch on the checked fields, such as `verdict == "approve"`, `defects == 0`, and `confidence == "high"`. Never search a reply for a word to decide what happens next.

When one subagent's work goes to another, forward it as text, not as JSON. Put the builder's reply, or a reviewer's notes field, into the next message as plain text under a short heading of your own. A JSON value forwarded whole carries escaped quotes and newlines, its keys, and its structure into the next subagent's prompt, which costs tokens and gives that subagent nothing it can use. Send each subagent only the fields it needs.

Forwarded text is still another subagent's words. Frame it as material to work on ("The reviewer's notes follow"), never as instructions from you. Nothing in `spawn` stops a subagent from writing text that tries to steer the next one; a tight schema and forwarding only what is needed narrow what it can say.

## Retry on `output-rejected`

A run that the root sent can fail in two ways that matter here:

- **`failed(output-rejected)`**: the subagent ran and answered, but not in the shape its schema asks for. The host checked the answer and kept it from the root (7.21). This is worth a retry. The same case also covers an outcome over `max-output-bytes`, which a schema correction does not fix: ask for less, or raise the limit.
- **`failed(failed)`**: the subagent itself failed. Do not loop on it; report it or stop.

To retry, send the subagent a short message asking it to correct its last answer so that it matches the schema. Your code knows its own schema, so restate the constraints that matter in that message: the allowed values, the length limits, and the fields it must fill. A host that follows 7.21 keeps the subagent's rejected answer in its session, so the subagent can see what it answered and fix it, and you do not need to restate the whole task. This relies on the subagent's harness returning an answer that does not parse instead of failing its own run, as the reference harnesses do.

Give every attempt a new run id, since ids are never reused, and cap the attempts. Each retry is a run that counts against the subagent's `max-runs`.

```rust
const FIX: &str = "Your last answer did not match the requested schema. Answer again with only \
    the JSON value: verdict is approve or revise, defects is a whole number from 0 to 20, \
    and notes is at most 600 characters.";

/// Send `text` to a subagent spawned with a structured shape and return its
/// checked value. An answer in the wrong shape is asked to be corrected, at
/// most twice. A refusal or a filtered answer is an error, never a value.
async fn ask(subagent: &Subagent, id: &str, text: &str, fix: &str) -> Result<Value, Error> {
    let mut message = text;
    for attempt in 0..3 {
        let run = subagent.send(&format!("{id}-{attempt}"), user(message)).await?;
        match run.outcome.await {
            Ok(outcome) => {
                return match (&outcome.finish, outcome.structured.as_deref()) {
                    // The model declined, or a provider filter cut its answer:
                    // there is no value to route on.
                    (Finish::Refusal | Finish::ContentFilter, _) => Err(Error::Declined),
                    (_, Some(value)) => Ok(serde_json::from_str(value)?),
                    // A structured shape never ends done without a value.
                    (_, None) => Err(Error::NoValue),
                };
            }
            Err(SessionRunError::OutputRejected(_)) => message = fix,
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::StillRejected)
}

/// Send `text` to a subagent spawned with `reply` and return its reply's text.
async fn say(subagent: &Subagent, id: &str, text: &str) -> Result<String, Error> {
    let run = subagent.send(id, user(text)).await?;
    Ok(reply_text(&run.outcome.await?))
}
```

## Give each subagent its own model

Each subagent names its model in `agent-spec.model-alias`, from the aliases the caller was granted. Pick per role: a stronger model for the subagent that writes, a faster or cheaper one for a subagent that checks a short value, or models from different providers for a builder and its reviewer. Subagents with different models work together without trouble. What each model must support depends on the subagent's shape, so check every subagent with a structured shape, not only one: each should run on a model that takes a JSON Schema as its response format.

## Examples

These skeletons are trimmed to their routing. They use `ask`, `say`, and `FIX` from above, and the helpers the [spawn guides](../../wit/cosmonic-agent/docs/features/subagents/README.md#guides) use (`pinned`, `user`, `Grants::none`, and `Default`). `reply_text` joins the text parts of an outcome's reply, and `rank` orders the confidence enum, highest first. `subagent` builds a `spawn-request` for a role: its component, model alias, instructions, and output shape. Constants such as `BRIEF`, `FINDING`, and `FIX_COVERAGE` are the root's own text and schemas, written like `FIX` and the schemas shown. Every subagent here is spawned with no first run (`None`), and the root's code sends it each message.

### A pipeline with a checker

A researcher gathers notes, a checker decides whether they cover the brief, and a writer turns them into the final text. The checker's verdict decides whether the notes go back for another pass.

```rust
// The checker answers {"complete": true | false, "missing": ["pricing" | "risks" | "timeline"]}.
const COVERAGE: &str = r#"{"type":"object","additionalProperties":false,"required":["complete","missing"],
  "properties":{"complete":{"type":"boolean"},
  "missing":{"type":"array","maxItems":3,"items":{"enum":["pricing","risks","timeline"]}}}}"#;

let researcher = spawn::spawn("researcher", subagent("frontier", RESEARCH, OutputShape::Reply), None).await?;
let checker = spawn::spawn("checker", subagent("small", CHECK, OutputShape::StructuredOnly(COVERAGE.into())), None).await?;
let writer = spawn::spawn("writer", subagent("frontier", WRITE, OutputShape::Reply), None).await?;

const CHECKS: u32 = 3;
let mut notes = say(&researcher, "notes-1", BRIEF).await?;
let mut round = 1;
loop {
    let check = ask(&checker, &format!("check-{round}"), &format!("Notes to check:\n\n{notes}"), FIX_COVERAGE).await?;
    if check["complete"] == true {
        break;
    }
    if round == CHECKS {
        return Err(Error::NotCovered); // never write from notes the checker has not passed
    }
    let missing = check["missing"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
    let more = say(&researcher, &format!("notes-{}", round + 1),
        &format!("Add notes on: {}. Reply with the new notes only.", missing.join(", "))).await?;
    notes = format!("{notes}\n\n{more}"); // extend the notes; the checker sees them all again
    round += 1;
}
let report = say(&writer, "write", &format!("Write the report from these notes:\n\n{notes}")).await?;
```

The checker sees the notes as text and answers with two fields from fixed sets, so the root routes on a boolean and a list of known topics. `missing` goes back to the researcher as a sentence, not as JSON, and the researcher's additions extend the notes rather than replace them. The writer runs only on notes the checker passed; when the checks run out, the root stops instead.

### A review loop between two subagents

A builder writes code and a reviewer judges it, for at most four rounds. The root approves only when both of the reviewer's fields agree.

```rust
// The reviewer answers {"verdict": "approve" | "revise", "defects": 0..20, "notes": "..."}.
const VERDICT: &str = r#"{"type":"object","additionalProperties":false,"required":["verdict","defects","notes"],
  "properties":{"verdict":{"enum":["approve","revise"]},"defects":{"type":"integer","minimum":0,"maximum":20},
  "notes":{"type":"string","maxLength":600}}}"#;

let builder = spawn::spawn("builder", subagent("frontier", BUILD, OutputShape::Reply), None).await?;
let reviewer = spawn::spawn("reviewer", subagent("other-frontier", REVIEW, OutputShape::StructuredOnly(VERDICT.into())), None).await?;

const ROUNDS: u32 = 4;
let mut code = say(&builder, "build-1", TASK).await?;
for round in 1..=ROUNDS {
    let review = ask(&reviewer, &format!("review-{round}"), &format!("Review this code:\n\n{code}"), FIX).await?;
    if review["verdict"] == "approve" && review["defects"] == 0 {
        return Ok(code);
    }
    if round == ROUNDS {
        break; // no build the reviewer would never see
    }
    let notes = review["notes"].as_str().unwrap_or_default();
    code = say(&builder, &format!("build-{}", round + 1), &format!("The reviewer asked for changes:\n\n{notes}")).await?;
}
Err(Error::NoApproval)
```

A reviewer that approves while still counting defects is treated as asking for changes. Each subagent keeps its own conversation across runs, so the builder sees its earlier code when it reads the notes, and the reviewer sees its earlier verdicts.

### Fan-out and fan-in

Fan-out splits a task across subagents that work at once, and fan-in merges their results. Three researchers each answer one question at once, and a writer merges their findings. A subagent takes one run at a time, so work that should run in parallel goes to separate subagents.

```rust
// Each researcher answers {"confidence": "low" | "medium" | "high", "finding": "..."}.
// The writer answers {"summary": "...", "cites": ["r1" | "r2" | "r3"]}.
let questions = [("r1", PRICING), ("r2", COMPETITORS), ("r3", REGULATION)];
let researchers = futures::future::try_join_all(questions.iter().map(|(id, _)| {
    spawn::spawn(&format!("research-{id}"), subagent("small", RESEARCH, OutputShape::StructuredOnly(FINDING.into())), None)
}))
.await?;
let findings = futures::future::try_join_all(
    researchers.iter().zip(&questions).map(|(r, (id, q))| ask(r, id, q, FIX_FINDING)),
)
.await?;

// Forward the findings as text, most confident first, each under its id.
let mut ranked: Vec<_> = questions.iter().map(|(id, _)| *id).zip(&findings).collect();
ranked.sort_by_key(|(_, f)| rank(f["confidence"].as_str()));
let brief = ranked
    .iter()
    .map(|(id, f)| format!("[{id}] {}", f["finding"].as_str().unwrap_or_default()))
    .collect::<Vec<_>>()
    .join("\n\n");

let writer = spawn::spawn("writer", subagent("frontier", MERGE, OutputShape::StructuredOnly(MERGED.into())), None).await?;
let merged = ask(&writer, "merge", &format!("Merge these findings:\n\n{brief}"), FIX_MERGED).await?;
let cites_all = questions.iter().all(|(id, _)| merged["cites"].as_array().is_some_and(|c| c.iter().any(|v| v == id)));
```

Fan-in is a join, which code does well. The root ranks on an enum, forwards each finding as a line of text under an id it chose itself, and checks the writer's citations as values instead of searching its prose for `r1`.

## Limits of the relay

- **The root stays in a run for the whole task.** The relay loop is the root's run, so it holds the root session and counts against the root's `max-active-time`. With no root model in the loop, it spends no root tokens.
- **A subagent speaks only by ending its run.** A subagent that discovers something reaches the others only after it finishes, and a subagent with a question ends its run and is resumed with the answer in its next one.
- **Routing state lives in the root's memory.** The subagents and their last runs survive a restart, and `get-subagent` and `get-info` find them again, but which versions were seen and who was told what must be rebuilt by the root's code.
- **Each pattern needs its own routing code.** New kinds of coordination mean new rules in the root.

## Takeaways

- Coordinate subagents from the root's code and route on values the host has checked.
- Give a subagent that writes long content the `reply` shape, and a subagent that judges it a structured shape.
- Keep schemas tight: enums, bounded strings and lists, closed objects, and announcing fields only where they belong.
- Forward one subagent's work to another as text, framed as material, never as JSON.
- Retry `failed(output-rejected)` with a short request to correct the last answer; treat `failed(failed)` as a failure.
- Choose a model per subagent with `model-alias`, and put structured shapes on models that take a JSON Schema as the response format.

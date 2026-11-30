/*
 * The order an agent offers the host's tools in when it lists them again
 * during a run.
 *
 * A host may change a workload's tools while a run goes on: it loads a tool,
 * or a person adds or removes one. An agent lists the tools again before each
 * model call to pick that up. Keeping the order stable keeps the prompt
 * stable: a tool still listed keeps its place, a new tool goes at the end,
 * and a tool no longer listed drops out. The same tools listed again, in any
 * order, come out exactly as before, so a provider's cached prompt prefix
 * still matches.
 *
 * No host imports, so it can be tested under Node.
 */

// `listed` in the order of `previous`: each tool in `previous` that is still
// listed keeps its place and takes its listed form, then the tools `previous`
// did not have follow in the order listed. Tools are matched by name and,
// when a name repeats, by which of that name they are.
export function inStableOrder<T extends { name: string }>(previous: readonly T[], listed: readonly T[]): T[] {
    const keys = (tools: readonly T[]) => {
        const seen = new Map<string, number>();
        return tools.map((t) => {
            const n = (seen.get(t.name) ?? 0) + 1;
            seen.set(t.name, n);
            return `${n}:${t.name}`;
        });
    };
    const left = new Map<string, T>();
    keys(listed).forEach((key, i) => left.set(key, listed[i]));
    const ordered: T[] = [];
    for (const key of keys(previous)) {
        const kept = left.get(key);
        if (kept) {
            ordered.push(kept);
            left.delete(key);
        }
    }
    // A Map keeps insertion order: what is left is in the order listed.
    return [...ordered, ...left.values()];
}

// `current` in the order its tools were first declared. A transcript that
// declares its tools in steps (Pi's system messages with `toolsAdded` and
// `toolsRemoved`) replays a changed definition as a removal and an addition,
// which would move that tool to the end. Ordered by first declaration, it
// keeps its place. A tool `declared` does not name goes last, in its order.
export function inDeclaredOrder<T extends { name: string }>(
    current: readonly T[],
    declared: readonly { name: string }[],
): T[] {
    const first = new Map<string, number>();
    declared.forEach((t, i) => {
        if (!first.has(t.name)) {
            first.set(t.name, i);
        }
    });
    const at = (t: T) => first.get(t.name) ?? Number.MAX_SAFE_INTEGER;
    // Array.prototype.sort is stable, so ties keep `current`'s order.
    return [...current].sort((a, b) => at(a) - at(b));
}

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

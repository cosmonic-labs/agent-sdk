use std::collections::{HashMap, VecDeque};

/// Keep surviving tools in their previous order and append additions in host
/// order. Repeated names match in occurrence order and keep their own metadata.
pub(crate) fn in_stable_order<'a, T>(
    previous: impl ExactSizeIterator<Item = &'a str>,
    listed: Vec<T>,
    name: impl Fn(&T) -> &str,
) -> Vec<T> {
    if previous.len() == 0 || listed.is_empty() {
        return listed;
    }

    let mut kept = Vec::new();
    kept.resize_with(previous.len(), || None);
    let mut slots = HashMap::<_, VecDeque<_>>::new();
    for (name, slot) in previous.zip(&mut kept) {
        slots.entry(name).or_default().push_back(slot);
    }

    let mut added = Vec::new();
    for tool in listed {
        match slots.get_mut(name(&tool)).and_then(VecDeque::pop_front) {
            Some(slot) => *slot = Some(tool),
            None => added.push(tool),
        }
    }
    kept.into_iter().flatten().chain(added).collect()
}

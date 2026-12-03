# 🥟 Sizing

A 🥟 (dumpling) measures the relative size of a work item. It is never a measure of time.

- **Base:** 1 🥟 is one contained behaviour change in one crate, with its tests. Reference item: the status line change of 2026-12-03 (profile before model; member name only with workspace peers).
- **Scale:** 1, 2, 3, 5, 8, 13, 20. Use the nearest value. Split an item that is larger than 20.
- **Scope:** the whole item: code, tests, fixtures, docs and premises.
- **Drivers:** each crate touched, each live premise, each change to stored state or config form, each concurrency or recovery path, and each client surface adds size.
- **Risk:** when a premise can cancel or reshape an item, write this next to its size.
- **When:** rate an item from its spec, then rate it again from the node count when it is planned.
- **Use:** add the sizes per phase, to compare items and phases. Never convert a size to dates or people.

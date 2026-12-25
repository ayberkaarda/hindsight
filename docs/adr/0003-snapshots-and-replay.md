# 0003: Snapshots plus replay instead of an undo log

Status: accepted, 2026-12-25

## Context

Going back needs the old state. It can be stored for every write, or computed again.

## Decision

A recording stores the results of host calls and, at intervals, the memory pages that changed. Every other state is computed by running forward from the nearest earlier snapshot.

Between two snapshots we also store which pages were written. A search for the last write skips each segment that did not touch the pages in question.

## Alternatives

- Undo log: a step back is immediate, but each store costs an entry. Billions of instructions would need many gigabytes and would slow recording far beyond our limit.
- Replay from the start only: the smallest file, but the time to reach a moment grows with the length of the recording.

## Consequences

- The distance between snapshots trades file size against seek time. The curve is measured and published.
- Everything depends on exact replay. Each recording stores state hashes, and `replay --verify` checks them.

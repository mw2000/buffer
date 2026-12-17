# buffer-engine

The reader's engine, with no IO: the live library, when each source is due
for a fetch, and the fetches in flight. Callers hand it the time, the
user's commands, and a `Fetcher`; it returns the ops it applied, which the
caller journals. The app drives it from the UI thread, where every call is
cheap, bounded, in-memory work; the simulator drives it from a seeded loop.
Healthy sources refresh on their kind's interval and failing ones back off
exponentially, with jitter, at most four fetches at a time.

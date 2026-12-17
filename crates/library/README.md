# buffer-library

The reader's state: folders, sources, entries, and read and star state.
The `Library` changes only through `Library::apply`, one `Op` at a time,
and ops are deterministic, so the live library, the journal's replica, and
recovery all fold the same history to the same state. It also answers the
views the window lists (Today, All Unread, Starred, a folder, a feed) and
checks its own invariants.

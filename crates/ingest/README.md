# buffer-ingest

Turns untrusted web input into bounded Buffer data. `FetchedFeed::ingest`
parses RSS, Atom, and JSON feeds into normalised entries;
`HtmlConverter` turns article HTML into the article model with an
iterative, depth-bounded walk; `Discovery` finds a feed's address in the
text typed into Add Feed or in a web page's alternate link. Everything here
is a pure function of its input, so the app runs it on worker threads and
the simulator runs it inline.

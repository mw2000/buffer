# buffer-opml

OPML import and export, the way feed readers trade subscription lists.
`Opml::parse` reads every feed outline with the folder it is in, bounded
and without duplicates; `Opml::export` writes the library's subscriptions
as OPML 2.0. Buffer's folders do not nest, so, as in `NetNewsWire`, a feed
nested several folders deep is imported into its outermost folder.

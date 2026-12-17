# buffer-ui

Buffer's window, on GPUI: a `NetNewsWire`-style reader with a sidebar of
smart feeds, folders, and feeds; a virtualized timeline; and an article
view. It owns the keyboard shortcuts, context menus, sheets, light and dark
themes, the floating glass surfaces, and frame timing. `Services` recovers
the library and starts the fetch and persistence threads on the real
adapters before the window opens; `Reader` is the window, which `main`
opens and the e2e suite drives headless.

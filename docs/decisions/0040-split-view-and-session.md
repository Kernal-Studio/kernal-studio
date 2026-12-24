# 0040. Split view and session

## Decision

### Areas

- **The editor view is a binary tree** (`areas.rs`): each cut divides an area in two, side by
  side or one above the other. Lines are dragged to resize; a minimum size is kept for every
  area.
- **Each area has its own tabs.** A right click on a tab offers "Split right" and "Split down".
  Tabs are dragged inside their bar, to another area, or onto its content.
- **Closing or moving the last tab of an area closes it**; the last area stays, empty.
- **One area has the focus**: the last one clicked. Menus, shortcuts, status bar, find bar and
  newly opened files are for it. A file already open is shown where it is.
- **A file shown twice is one document**: same text, same undo history, one save. The cursor,
  the scroll position and the folded blocks belong to each area. Closing one of its tabs asks
  nothing.
- **An asset shown twice** has one editor per area (tool, zoom, selection); when one saves, the
  other reads the file again.
- **Documentation shown twice** becomes two tabs, each with its page and history.

### Session

- **`.c64/session.toml` holds the view**: the tree of the areas, their tabs, the focus, and the
  place in each document (cursor and scroll position; page and contents for the documentation).
  Left out of Git.
- Written when the project or the IDE is closed, and every second if something changed.
- **Files that are gone are left out**; if nothing remains, the main file is opened. Files
  outside the project are kept with their absolute path.
- Not kept: selections, undo history, history of the documentation tabs, tool and zoom of the
  asset editors.

### Implementation

`Areas` knows documents by `Document::id` and draws nothing. `Document::use_view(area)` puts the
view of an area in place before drawing; after the frame, that of the focused area is back.
`share_undo` hands the undo history from one text widget to another. `areas::Shape<T>` is the
tree without identifiers, for `session.rs`.

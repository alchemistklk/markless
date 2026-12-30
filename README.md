# Markless

Markless is a terminal markdown viewer and editor with image support. It is focused on fast navigation, clear rendering, and sensible defaults for long documents.

## Rex reader

This branch builds on upstream v0.9.29. Build with `cargo build --locked --release`.
To try the reader in an existing terminal pane, run

```sh
MARKLESS_READER=1 MARKLESS_SOURCE_DIR="$PWD" \
  target/release/markless --theme dark --watch --no-toc answer.md
```

The terminal controls the text face, point size and ANSI palette. For Alchemy,
use JetBrainsMono Nerd Font Mono with PingFang SC as the fallback at 11 pt.
The reader uses local fonts for diagram labels and Chinese equation annotations.
Mathematical notation keeps Typst's math face. Graphics scale with terminal
cells and shrink to fit narrow panes. A graphics-capable terminal gives the
best results.

In reader mode, fenced HTML, standalone HTML pages and linked local HTML
files render as static graphics. Press **v** to toggle selectable source.
A short-lived invocation of this same binary handles layout with Blitz and
CPU painting with Vello. No webview or background service is needed.
Inline CSS, SVG and embedded base64 PNG/JPEG/WebP images are supported.
Scripts, network requests, external stylesheets and media playback are
disabled. Unsupported layouts and oversized pages can fall back to source.
The reader limits each HTML render to 512 KiB of input and 8 million pixels.

On macOS, the reader looks for the regular mono face in `~/Library/Fonts`
and resolves PingFang SC with Homebrew's `fc-match` when available, with
Hiragino Sans GB as fallback. To point to other local files, set
`MARKLESS_MONO_FONT`, `MARKLESS_CJK_FONT` and, for a collection,
`MARKLESS_CJK_INDEX` (zero-based). No system font is shipped in this fork.

Press **m** to toggle terminal selection, **Esc** to return from a linked
document and **?** for help. Relative links in the watched answer use
`MARKLESS_SOURCE_DIR`. Replacing it with a new answer returns to the top.
An unchanged refresh keeps the current scroll position.

## Screenshots

![Table of Contents sidebar](<images/table of contents.png>)
![Directory browse mode](<images/browser.png>)
![Inline image support using Kitty](<images/image support.png>)
![Code syntax highlighting](<images/code highlighting.png>)
![Table Support](images/tables.png)
![Editor mode](images/editmode.png)

## Features

- Markdown rendering with headings, lists, tables, block quotes, code blocks, footnotes, task lists, and description lists
- Syntax-highlighted code blocks with lazy highlighting for performance
- Inline images (Kitty, Sixel, iTerm2, and half-block fallback) with auto-detection
- Mermaid diagram rendering (SVG rasterized inline, click to open full SVG)
- LaTeX math rendering — inline `$...$` as Unicode, display `$$...$$` and ` ```math ``` ` as images via Typst
- CSV files and ` ```csv ``` ` code blocks rendered as formatted tables
- Binary file viewing with hex dump display
- Built-in editor mode with save, undo-friendly exit, and conflict detection
- External editor support (`--editor vim`, `--editor hx`, etc.)
- Directory browse mode with file preview
- Table of contents sidebar with keyboard and mouse support
- Search with incremental matching, match count, and highlight
- Anchor and footnote navigation within documents
- File watching for live reload
- Link hover and click (including image placeholders and rendered diagrams)
- Line selection with mouse drag and copy (pbcopy on macOS, OSC 52 fallback)
- Opens image files directly (png, jpg, gif, webp, svg, avif, and more)
- Auto theme detection via OSC 11 terminal query
- Fast scrolling with stable layout and reflow on resize

## Installation

### Development (from source)

```bash
cargo install --path .
```

### Production (from crates.io)

```bash
cargo install markless
```

## Usage

```bash
markless README.md          # View a file
markless .                  # Browse current directory
markless                    # Browse current directory (default)
markless src/               # Browse a directory
```

When given a directory, markless opens in browse mode: the sidebar shows the file listing and the first markdown file (or first file) is previewed automatically. Navigate with arrow keys, press Enter to open, and Backspace to go to the parent directory.

## Command Line Options

- `--watch`  Auto-reload on file changes
- `--no-mouse-select`  Disable markless mouse selection capture
- `--mouse-select`  Re-enable markless mouse selection capture (overrides saved `--no-mouse-select`)
- `--no-toc`  Hide the table of contents sidebar
- `--toc`  Start with TOC visible
- `--no-images`  Disable inline image rendering (show placeholders only)
- `--image-mode <kitty|sixel|iterm2|halfblock>`  Force a specific image rendering protocol
- `--force-half-cell`  Force half-cell image rendering (shortcut for `--image-mode halfblock`)
- `--wrap-width <COLS>`  Maximum content width for word-wrapping
- `--theme <auto|light|dark>`  Force highlight theme background (`auto` queries the terminal via OSC 11)
- `--no-inline-math`  Render inline math as images instead of Unicode text
- `--inline-math`  Re-enable inline Unicode math (overrides saved `--no-inline-math`)
- `--perf`  Enable startup performance logging
- `--render-debug-log <PATH>`  Write render/image debug events to a file
- `--editor <cmd>`  Use an external editor instead of the built-in one (e.g. `--editor vim`, `--editor "emacsclient -t"`)
- `--no-editor`  Disable the external editor (use the built-in editor)
- `--save`  Save current flags as defaults in the global config
- `--clear`  Clear saved defaults in the global config

Config files:
- Global (macOS): `~/Library/Application Support/markless/config`
- Local override: `.marklessrc` in the current directory

## Key Bindings

Navigation
- `j` / `k` or arrows: scroll
- `Space` / `PageDown`: page down
- `b` / `PageUp`: page up
- `Ctrl-d` / `Ctrl-u`: half page
- `g` / `G`: top / bottom

Search
- `/`: start search
- `Enter`: next match
- `Esc`: clear search

TOC
- `t`: toggle TOC
- `T`: toggle + focus TOC
- `Tab`: switch focus
- `j` / `k`, arrows, `Enter` / `Space`: navigate + jump
- `h` / `Left`: collapse (parent directory in browse mode)
- `l` / `Right`: expand (enter directory in browse mode)

Browse
- `B`: enter directory browse mode
- `F`: return to file-only mode (heading TOC)
- `Backspace`: navigate to parent directory (in TOC)

Editor
- `e`: enter edit mode
- `Ctrl-e`: toggle edit mode (enter or exit)
- `Esc`: return to view mode
- `Ctrl-s`: save file
- Arrows, Home/End: navigate
- `Ctrl+Left` / `Ctrl+Right`: word movement
- `Ctrl+Home` / `Ctrl+End`: buffer start / end
- PageUp/PageDown: scroll editor

Other
- `w`: toggle watch
- `r` / `R`: reload file
- `o`: open visible links (1-9)
- `?` / `F1`: toggle help
- `q` / `Ctrl-c` / `Ctrl-q`: quit

Mouse
- Scroll wheel: scroll
- Click links or images: open
- Hover link/image: show URL
- Click + drag: select lines and copy

## License

MIT

# Markless · Rex reader

This fork of [Markless v0.9.29](https://github.com/jvanderberg/markless/tree/v0.9.29)
adds a reading mode for narrow terminal panes. Markdown, Chinese text,
tables, LaTeX and Mermaid share the terminal grid. Search for a diagram
label with **/**, select an equation or resize the pane to reflow the page.

## Try the reader

With Rust and Cargo installed, run these commands in a terminal. The
repository pins the toolchain in [rust-toolchain.toml](rust-toolchain.toml).

```sh
git clone https://github.com/alchemistklk/markless.git
cd markless
cargo build --locked --release
MARKLESS_READER=1 target/release/markless --theme dark --no-toc --watch examples/16-reader.md
```

The [sample article](examples/16-reader.md) combines a routing decision,
a diagram, a table and an equation. Replace the path with your own Markdown
file. The reader runs in an existing pane without a Rex or Codex installation.
Omit `MARKLESS_READER=1` to use the standard viewer.

### Text layout

The reader centers prose in a column up to 96 terminal cells wide. Resize
the pane to reflow the text. A wide character can occupy two cells.

- Display math supports fractions, scripts, matrices, labeled braces and
  simple aligned equations. Inline math stays in the paragraph.
- Mermaid flowcharts, sequence, state, class, ER and pie diagrams use text.
  Simple trees can switch to indentation when the pane narrows.
- Unsupported or oversized blocks can fall back to wrapped source.
  Equations and diagrams require no terminal graphics protocol.

The terminal controls fonts and colors. Use a monospace font with a CJK
fallback for Chinese labels. Headings use ANSI slot 4 and links use slot 12.
On macOS, one example is JetBrainsMono Nerd Font Mono with PingFang SC at 11 pt.

### Images and static HTML

Images keep their aspect ratio and fit within 88 columns and 24 rows.
The reader also limits image height to 40% of the visible pane, with a
minimum of one row. In Rex, supported local or embedded PNG, JPEG and WebP
images in Markdown load in the background, even alongside missing files or
other image formats. Other Markdown image formats and terminal protocols
can still decode synchronously.

Standalone HTML articles with images, links or a main section use native
text, headings, tables and links. Press **o** to review
visible links and **v** to switch to the source. The article reader supports
up to 64 MiB of HTML. It measures images before layout and decodes one at a
time, starting with visible items. It retains only the viewport and half a
screen on each side. Embedded and document-relative PNG, JPEG and WebP files
are supported up to 16 MiB and 8 million pixels each. Relative images must
stay within the document directory. Broken images leave the text readable.

A thin bar marks each caption below its image. Markdown uses the image’s
alt text. An HTML figure caption takes precedence over the image title
and alternative text. Unlabeled covers have no caption.
The reader rechecks the terminal's reported pixel dimensions after a split
or font change to keep the reserved rows aligned with the displayed image.

Short styled HTML fragments still use Blitz and Vello for a static graphic.
This path supports inline CSS, SVG and embedded PNG/JPEG/WebP images and
limits a render to 512 KiB of input and 8 million output pixels. Neither
mode runs scripts, plays media or automatically fetches network resources.
Article mode does not reproduce CSS styling or interactive controls.

For HTML on macOS, the reader looks for the regular mono face in `~/Library/Fonts`
and resolves PingFang SC with Homebrew's `fc-match` when available, with
Hiragino Sans GB as fallback. To point to other local files, set
`MARKLESS_MONO_FONT`, `MARKLESS_CJK_FONT` and, for a collection,
`MARKLESS_CJK_INDEX` (zero-based). No system font is shipped in this fork.

### Navigation

Press **/** to search text, including captions, and **Enter** to jump to
the next match. Drag in either direction to copy text. Selecting either
half of a wide character copies the whole character. The caption bar stays
out of search results and copied text.

Press **m** to toggle terminal selection, **Esc** to return from a linked
document and **?** for help. For a generated Markdown file in a cache, set
`MARKLESS_SOURCE_DIR` to the original directory to resolve relative links.
Replacing the watched file with new content returns to the top.
An unchanged refresh keeps the current scroll position.

See [Reader rendering](docs/reader-rendering.md) for layout details and
checks you can run in Rex.

## Standard viewer screenshots

![Table of Contents sidebar](<images/table of contents.png>)
![Directory browse mode](<images/browser.png>)
![Inline image support using Kitty](<images/image support.png>)
![Code syntax highlighting](<images/code highlighting.png>)
![Table Support](images/tables.png)
![Editor mode](images/editmode.png)

## Standard viewer features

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

### Install this fork from a local checkout

```bash
cargo install --locked --path .
```

Run `MARKLESS_READER=1 markless path/to/file.md` to enable the reader.

### Upstream package

The following command installs the upstream package from crates.io.
Use the source build above for the reader features in this fork.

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

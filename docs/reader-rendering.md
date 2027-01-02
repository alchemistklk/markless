# Reader rendering

Set `MARKLESS_READER=1` before starting Markless. The process caches the flag.
Leave it unset to exercise the default viewer.

## From source to terminal cells

For standalone HTML articles, `document::article::Article` adapts the DOM to
Markdown text, link targets and image references. It keeps the original source
and discards the DOM. Resize reflows the text through the document parser.
This preserves searchable prose and selectable links. It does not reproduce
browser layout or run scripts. Compact styled fragments can still use the
separate static HTML renderer.

The reading column centers up to 96 cells of text in the available pane.
With the contents pane closed, a 44-column terminal leaves 40 cells for prose.
Use the same column origin for wrapping, drawing figures and mouse hit-testing.
Measure extended grapheme clusters in display cells. A drag touching either
half of a wide character must copy the whole cluster, including combining
marks or joined emoji. Keep decorative caption bars out of copied text.

Prose inherits the terminal foreground. Headings use ANSI Blue (4), which
Rex Alchemy maps to lavender. Links use LightBlue (12). Other palettes can
show different colors.

## Figures and scrolling

Fit figures using the terminal's cell dimensions and preserve aspect ratio.
Allow four cells of horizontal space within the column. Cap each figure at
88 columns and 24 rows, with a further height limit of 40% of the viewport
rounded down to at least one row.

HTML articles reserve rows from image dimensions before decoding pixels.
A single background worker decodes and scales images near the viewport.
Article assets are restricted to supported embedded images and local files
under the article base directory. Remote image URLs must not trigger fetches.
On Kitty, Markdown classifies each image independently. The worker handles
supported raster images while the synchronous renderer handles other sources.
Both paths retain the same viewport range. Reflow preserves measured heights
from both paths, even after eviction. A missing file must not force other
images to decode on the UI thread. With graphics disabled or an asset
unavailable, keep alt text and links readable without exposing encoded data
or internal keys.

Kitty can encode a whole image row in one buffer cell. Give that cell the
visible row width so Ratatui's frame diff can repaint uncovered cells when
scrolling from a wide image to a narrower one or back to selected text.

## Acceptance checks

- Run `cargo test --test native_reader --test reader_mixed_type` for native
  content and mixed articles.
- Run `cargo test --test reader_layout --test reader_selection --test reader_fallback`
  for column bounds, reverse drags and disabled graphics.
- Run `cargo test --test reader_image_budget` for mixed image formats,
  missing files, resize and cache eviction.
- Run `cargo test --lib kitty_scroll` to replay frame differences across
  cached images and selected text.
- In Rex, resize a split while reading an illustrated article. Scroll in both
  directions as images arrive. Check that captions stay with their figures,
  link hit areas follow the text and no image remnants cover prose.
  Buffer tests cannot verify the terminal's palette or graphics behavior.

## Design references

- Follow the [W3C Chinese layout guidance](https://www.w3.org/TR/clreq/#prohibition_rules_for_line_start_end)
  for opening and closing punctuation when a break can move by one cluster.
  Keep code literals and source text intact.
- Use the distinction between [wrapping and ellipsis in Rich](https://rich.readthedocs.io/en/stable/console.html#overflow).
  Reflow paragraphs and captions. Shorten filenames and one-line controls.
- Treat each frame as a complete [Ratatui buffer](https://ratatui.rs/concepts/rendering/).
  A [Kitty Unicode placeholder](https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders)
  represents image content. An overlay must leave uncovered rows addressable.
  Place the first upload on a row that will actually reach the terminal.

## Reproducing a scroll regression

Use a local article containing landscape, portrait and small figures. At
214 × 67 cells, page down, scroll 16 lines and then another 12. Jump to the
end and back. Open and close the link picker and help. The same viewport
must restore the same text and image extents. Repeat at 44 × 28, then
change only the terminal height. Check a document with 100 figures as well.

Pass `--render-debug-log /path/to/private.log` to compare `frame.prep`,
`frame.draw`, `render.document` and `render.image.blit`. Keep logs private.
Count rows per figure, since multiple figures can be visible together.
Compare cold and warm frames separately. A submitted frame does not
measure when the terminal finishes displaying the pixels.

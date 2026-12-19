# Brother PES embroidery files (.pes), export

StencilCraft writes PES files so that outlines and filled shapes drawn or imported here can
be sewn on a home embroidery machine. Status: **write only, lossy, not yet checked on a machine** (see
[Verification](#verification)).

Writer: [`crates/embroidery`](../../crates/embroidery/src/lib.rs). `codec` holds the file
layout, `plan` (running stitch) and `satin` (satin bands) turn a contour into needle
positions, `fill` turns the inside of a shape into them, and `lib.rs` decides what part of a document is sewn and how. The codec has no StencilCraft types in it and mirrors the shapes of the
embroidery reader proposed for craft-libs (storytold/craft-libs#3656), so it can move there.

## Sources

PES is a vendor format with no published specification. Everything here comes from public
prose descriptions written by the embroidery community, retrieved on 2026-12-08:

- <https://edutechwiki.unige.ch/en/Embroidery_format_PES>: sections "Header", "Version 1
  header section" and "Write Truncated PES v.1".
- <https://edutechwiki.unige.ch/en/Embroidery_format_PEC>: sections "PEC Header", "PEC
  stitch list subsection", "Commands", "PEC thumbnail image subsection" and "Writing PEC".

We did not read any implementation of the format: not Ink/Stitch, pyembroidery, libembroidery
or any other project's code. We did not run or inspect vendor software. Several header fields
are recorded in the description only as values "typically" seen; they are written as given and
marked below.

## What is sewn

- Every visible operation except guides, in document order, becomes one **colour block**.
  The machine stops between blocks so the thread can be changed. An operation with nothing
  to sew makes no block.
- A member shape that has a fill (a fill colour, gradient or pattern) and a closed contour
  is **filled** first, with the fill stitch of its operation (see [Fills](#fills)). Its
  outline is sewn over the ends of the fill's rows.
- Every contour of every visible member shape is sewn along its outline. Shapes that belong
  to no operation are not exported, as with G-code. How it is sewn depends on the shape's
  **line width** (`production.stroke_width_mm`; see [Line width](#line-width)):
  - A line of 1 mm or wider is sewn as a **satin band** of that width: the needle goes from
    one edge of the band to the other, across the line, and advances along it by the satin
    spacing (default 0.4 mm, 0.2 to 5 mm). The line is the middle of the band. Round a curve
    or a corner the stitches turn gradually, so they fan out instead of changing direction
    at once. Where they crowd together on the inside of a tight bend or corner, every other
    stitch stops short of the edge, so the needle does not keep hitting one spot. A band is
    at most 10 mm wide (our own cautious limit); a wider line is sewn 10 mm wide and the
    report says so.
  - Any other shape is sewn as **running stitch**: a single line of stitches.
- Running stitches are spaced evenly by arc length, no further apart than the stitch length
  (default 2.5 mm, 0.5 to 12 mm). Corners sharper than 20° stay needle positions. Details
  shorter than 0.3 mm are merged into their neighbours, so that no stitch is that short; the
  stitch beside such a detail can then be up to 0.3 mm longer than the stitch length. A
  contour shorter than 0.3 mm is left out and counted in the report.
- With lock stitches on (the default), each contour starts and ends with a short back step
  so the thread does not pull out. On a satin band the step lies on the line, where the
  band covers it.
- Between two contours of the same block the needle travels without sewing, after a trim
  (default) or as a plain jump. Where one contour ends on the needle position the next one
  starts on (the file's grid is 0.1 mm), there is nothing to travel and the needle sews on
  without a trim.

## Fills

A shape is filled when it has a fill and at least one closed contour. A contour inside
another is a hole (even-odd, as the canvas draws it). The fill is sewn in the thread of the
shape's operation, whatever the fill colour is: one operation is one colour block.

There are four fill stitches. They are our own design from what each stitch is; none is
taken from another program.

| Stitch | Name in commands | What is sewn | Spacing |
| --- | --- | --- | --- |
| Tatami | `tatami` | Close rows of stitches of the stitch length. The needle positions are shifted from row to row (by 0, ½, ¼, ¾ of a stitch, repeating), so they form no lines across the rows. | between rows: 0.4 mm (0.2 to 10) |
| Split satin | `split-satin` | Close rows that each run from edge to edge, as in a satin band. A row longer than 7 mm is divided into equal stitches; in every second row the dividing positions are shifted by half a stitch. | between rows: 0.4 mm (0.2 to 10) |
| Cross stitch | `cross` | A grid of crosses, counted from the document's origin so that shapes next to each other share it. Every grid square whose centre is inside the shape gets both diagonals, however narrow the shape is there. | size of one cross: 2 mm (1 to 8) |
| Open rows | `open` | Rows of running stitch set apart, so the fabric shows between them. | between rows: 2 mm (0.2 to 10) |

The rows lie level by default; the fill angle turns them (and the cross grid) by up to 360°
either way.

How the needle moves:

- Rows that lie under each other without a split are sewn as one section, there and back,
  with a short step along the edge from one row to the next. Where the shape forks, has a
  hole or two arms meet, a new section starts; the section whose corner is nearest is sewn
  next. The needle sews on into it only where the shape itself carries on: from the row it
  stopped on to the next row, between stretches that lie over each other. Everywhere else it
  travels (trim or jump), also over a gap narrower than a row spacing between two parts, so
  a shape with a hole or with arms costs a few trims. A stretch of a row shorter than 0.3 mm
  is left out.
- A row of crosses is sewn as a zigzag of diagonals to its end, one stitch up the side of
  its last square, and the other diagonals back. That upright stitch at the end of each row
  is visible. The next row starts where the last one ended when it begins within three
  crosses and crosses lie all along the way; the needle then moves along the grid line, a
  square at a time.
- With lock stitches on, every section starts and ends with one.

### Which stitch an operation gets

The export has one standard fill stitch (tatami unless told otherwise; `none` leaves fills
out, and the report then says how many shapes were not filled). An operation gets a stitch
of its own **through its colour**: the export takes a list of "operations of this colour
are filled like this" (stitch, and optionally spacing and angle). The document keeps each
operation's colour (`operation.set-color`), but has no field for a fill stitch, so the list
is not part of the document:

- Desktop: the cog on an operation's row opens **Operation settings**; **Embroidery fill**
  chooses the stitch, with **Row spacing** (or **Cross size**) and **Fill angle**. The choice
  is kept in the app's preferences under the operation's colour and so applies to every
  operation of that colour, in every document. An operation without a colour of its own is
  given the one it is shown in when a stitch is chosen for it.
- CLI: `--fill-for COLOUR=STITCH[,SPACING[,ANGLE]]`, repeatable, such as
  `--fill-for '#ff0000=cross,2.5' --fill-for '#0000ff=open,2,45'`.
- MCP: `fills: [{colour, fill, spacing?, angle?}]`.

Operations of a colour not in the list, or with no colour, get the standard fill
(`--fill`, `--fill-spacing`, `--fill-angle`; `fill`, `fill_spacing`, `fill_angle`).

## What is not written

- **Underlay and pull compensation.** Fills and satin bands are sewn straight onto the
  fabric with no stitching under them, and rows end exactly at the outline: on stretchy
  fabric a fill can come out narrower than drawn. Every export with a fill says so.
- **Hidden travel in fills.** Between sections of a fill the needle leaves the fabric; it
  does not run under stitches that are still to come.
- **A fill stitch per shape, or kept in the document.** The stitch goes by the operation's
  colour (see above). The canvas shows a filled shape in its fill colour, not its stitches.
- **Pointed corners and split bands.** The outside of a corner in a satin band comes out
  rounded, and a wide band is not split into shorter stitches.
- **Thread colours.** The file names entries of the machine's built-in thread palette by
  number. No table of that palette is included here, so block *n* names palette entry *n*
  (starting over after 64 blocks) and the colour the machine shows is not the operation's
  colour. The export report lists the blocks in sewing order with their operation names;
  every export carries this warning. After exporting multiple blocks, the desktop app
  shows the full sewing order with the palette number for each operation.
- **Hoop selection.** The hoop size is used only to refuse a design that cannot fit
  (100 × 100 mm by default; the desktop app takes the smaller of 100 × 100 and 130 × 180
  that fits). It is not stored: a version 1 file has no hoop field we write.
- **The PES design part.** The part of the file the vendor's editor reads is the empty
  version 1 document. Vendor software may show the stitches without editable objects.
- **Reading.** There is no PES import in StencilCraft.

## Line width

A shape's line width is its stroke width in the document (`production.stroke_width_mm`, 0 to
100 mm; none means a hairline). It comes from one of two places:

- The shape: **Panels › Stroke** in the desktop app, or the command
  `shapes.set-stroke-width {ids, width_mm}` (`null` clears it) through MCP or
  `run --command`.
- The export: `--line-width MM` (CLI) or `line_width` (MCP) gives a width to every shape
  that has none of its own.

A width above 10 mm is sewn 10 mm wide (the export says so). SVG import does not read
`stroke-width`, so drawings from other programs arrive without line widths; the shared SVG
reader does not report it.

## File layout as written

All multi-byte numbers are little-endian unless noted. Lengths are in units of 0.1 mm. The
needle moves are relative, with y pointing down, the same as the document.

| Part | Bytes | Content |
| --- | --- | --- |
| PES part | 22 | `#PES0001`, the offset of the PEC part as u32 (22), then ten zero bytes: an empty version 1 document |
| PEC header 1 | 512 | `LA:` and the design name padded with spaces to 16 characters, a carriage return, 12 spaces, `FF 00`, the preview size in bytes per row and rows (`06 26`), 12 spaces, the number of colour blocks minus one, one palette index per block, spaces to the end |
| PEC header 2 | 20 | `00 00`; a u24 with the distance from this section's start to the previews; `31 FF F0` (typical); design width and height as i16; `01E0` and `01B0` (typical); where the stitch list starts, measured from the design's top-left corner, as two big-endian 12-bit values flagged `90`: always zero here |
| Stitches | varies | see below |
| Previews | 228 each | one for the whole design, then one per colour block |

Stitches are pairs of x and y steps. A step from −63 to 63 is one byte (7-bit two's
complement). A larger step is two bytes: the high bit set, then 12 bits of two's complement,
up to ±2047 (204.7 mm). A two-byte step also carries flags: `10` for a jump and `20` for a
trim. A move longer than that is split into several jumps; a single stitch longer than that
is refused. `FE B0` followed by a byte that alternates between 2 and 1 changes colour, and
`FF` ends the list. The list starts at the design's top-left corner and jumps to the first
needle position.

Previews are 48 × 38 pixels at one bit per pixel, six bytes per row, with the lowest bit of
each byte as the leftmost pixel. The bit order is deduced from the sample frame in the
description, not stated there outright. StencilCraft draws the stitch lines scaled to fit
with a three-pixel margin.

### Where the description is unclear

These are the points where the description contradicts itself or says nothing, and what the
writer does. They are the first places to look if a machine rejects or misplaces a design.

- **Where the stitch list starts.** One passage has the header state the start, measured
  from the design's corner; another says the first move is measured from that corner
  whatever the header states. The writer states a start of zero and begins with a jump from
  the corner to the first needle position, which is right under both.
- **Width of the preview offset.** A table gives two bytes followed by a constant `00 31`;
  the writing notes give three bytes followed by `31`. The bytes are the same until the
  stitch list passes about 65,000 bytes (roughly 30,000 stitches). The writer uses three.
- **Order around a colour change.** The writer changes colour where the last block ended,
  then jumps to the next block's start. It writes no trim before a colour change or before
  the end of the list. The description does not say whether a machine expects one.
- **Preview bit order.** The prose says the highest bit comes first; the sample picture
  given there only forms a closed frame when the lowest bit is the leftmost pixel. The
  writer follows the sample. This affects only the picture on the machine's screen.

Limits: 2,000,000 stitches, 255 colour blocks, a design at most 3276.7 mm on a side, and a
design name of eight characters from letters, digits, space, `-` and `_`.

## Verification

Checked by tests: a decoder written for the tests reads every file back, and the stitches
land where the design put them; satin bands keep their width along straight lines and
curves, alternate sides and close on closed outlines; fills stay inside their shape, leave
holes open, cover the area at their spacing and keep to the longest stitch; every square of
a cross stitch fill has both diagonals; the header's sizes and offsets agree
with the bytes that follow; steps of every size and sign survive; colour blocks, trims and jumps appear where
expected; previews show the design.

**Not checked:** no file from this writer has been loaded on an embroidery machine or opened
in another program. The decoder in the tests was written from the same description as the
writer, so a misreading of that description would pass the tests. Before relying on an
export, sew a small test design. Reports from real machines are welcome; samples from a
machine or vendor software belong in the gitignored `corpora/` directory, not in the
repository.

## Use

- Desktop: **File › Export › Embroidery Stitches (PES)…**
- CLI: `stencilcraft-cli run --in FILE --export OUT.pes [--stitch-length MM] [--hoop WxH]
  [--no-lock-stitches] [--line-width MM] [--satin-spacing MM]
  [--fill tatami|split-satin|cross|open|none] [--fill-spacing MM] [--fill-angle DEG]
  [--fill-for COLOUR=STITCH[,SPACING[,ANGLE]]]...`
- MCP: `export_pes` (`export.pes`), see [`../mcp.md`](../mcp.md).

# File formats

Every foreign file format plugs into one seam:
[`stencilcraft_doc::format::FormatHandler`](../../crates/doc/src/format.rs).

```rust
pub trait FormatHandler: Sync {
    fn name(&self) -> &'static str;                 // "Silhouette Studio (.studio, .studio3)"
    fn extensions(&self) -> &'static [&'static str]; // lower case, no dot
    fn sniff(&self, bytes: &[u8]) -> bool;           // magic-byte match
    fn capabilities(&self) -> Capabilities;          // read/write Fidelity + notes
    fn read(&self, bytes: &[u8], name: &str) -> Result<Converted<Document>, String>;
    fn write(&self, doc: &Document) -> Result<Converted<Vec<u8>>, String>; // default: unsupported
}
```

- **Detection.** `format::pick(handlers, path, bytes)` tries content first (`sniff`), then
  the extension. `format::read_path(handlers, path)` reads a file through whichever handler
  claims it. It returns `Ok(None)` for native `.stencilcraft` files and for files no handler
  claims, so the caller falls back to the native loader.
- **Capabilities.** `Fidelity::{None, Lossy, Lossless}` for each direction, plus
  plain-language `notes` on what does not round-trip. A UI shows these before open or save,
  the way Silhouette Studio warns when you save in a legacy format.
- **Warnings.** `Converted { value, warnings }` carries what a particular file lost, such as
  skipped records or an assumed page size. The CLI prints them to stderr. MCP `doc.open`
  returns them as `warnings`.
- **Untrusted input.** `read` must be bounded (size and count caps), must check every length
  against the bytes really present, must never panic, and must fail closed. It rejects what
  it cannot interpret rather than guessing. Each reader ships a truncation and bit-flip corpus
  test.
- **Imports are never save targets.** Saving an opened foreign file writes `.stencilcraft`
  unless the user picks a format with a writer.

## Handlers

| Format | Crate | Read | Write | Notes |
| --- | --- | --- | --- | --- |
| Silhouette Studio `.studio` (v2), `.studio3` (v3) | `crates/studio` over craft-libs' `craft-silhouette-studio` | lossy | none yet | [silhouette-studio.md](silhouette-studio.md). Protected store designs are rejected |
| Silhouette/Graphtec GSD, GSP | none yet | none | none | no samples yet |
| SVG / SVGZ | `crates/svg` | yes | yes | SVGZ compression and text decoding are shared through `craft-svg` |
| Brother PES embroidery `.pes` (version 1) | `crates/embroidery` | none | lossy | [pes.md](pes.md). Export only, outside the `FormatHandler` seam: outlines as running stitch, or as satin bands where a shape has a line width; fills as tatami, split satin, cross stitch or open rows; no underlay, no thread colours. Not yet checked on a machine |

Wired in: CLI `import --in FILE` and every `--in FILE` (`run`, `tile-preview`, `cut`,
`print-cut`), and MCP `doc.open` / `doc_open`. PES export is wired in as CLI
`run --export OUT.pes`, MCP `export.pes` / `export_pes` and the desktop File › Export menu.

## Vendor file compatibility

The desktop **Help → Design File Compatibility** reference shows vendor families and software file formats. It is informational; it does not select a device, change document settings, or assert hardware compatibility.

| Vendor families | Vendor software and accepted design formats | StencilCraft file support | Direct device integration |
| --- | --- | --- | --- |
| Silhouette Cameo, Portrait, Curio | Silhouette Studio: STUDIO/STUDIO3, DXF, raster images; SVG/PDF depend on the Studio edition | Partial read-only STUDIO/STUDIO3 import (outlines and page size; no protected files); standard SVG/DXF import and export | Preliminary existing integration; physical hardware coverage incomplete |
| Cricut Joy, Explore, Maker, Venture | Design Space: SVG, DXF (desktop only) and common raster images | Standard SVG/DXF import and export; no native cloud project import or export | Not available |
| Brother ScanNCut CM, ScanNCut DX (SDX) | CanvasWorkspace: SVG, DXF, CWPRJ and FCM | Standard SVG/DXF import and export; no CWPRJ/FCM import or export | Not available |

StencilCraft also exports PNG and JPEG images. Foreign format support does not imply full round-trip fidelity, model compatibility, or endorsement by a vendor. These are file format descriptions, not instructions for device operation.

Vendor references (public documentation):

- Silhouette: [file formats and editions](https://silhouetteamerica.freshdesk.com/support/solutions/articles/35000282776-file-types-and-features), [product families](https://silhouetteamerica.freshdesk.com/support/solutions/articles/35000273294-installing-and-using-silhouette-studio).
- Cricut: [Design Space FAQ](https://help.cricut.com/hc/en-us/articles/360009503353-Design-Space-FAQ), [supported uploaded image formats](https://help.cricut.com/hc/en-us/articles/360009556313-How-to-upload-images-into-Design-Space).
- Brother: [CanvasWorkspace formats](https://support.brother.com/g/b/faqend.aspx?c=au&faqid=faqh00100943_000&lang=en&prod=hf_sdx2250deas), [CanvasWorkspace families](https://help.brother-usa.com/app/answers/detail/a_id/154278/p/5877).

## Clean-room rule for proprietary formats

We learn formats only from files we create ourselves in the reference apps, by comparing
samples that differ in one thing, plus public prose documentation cited by URL. We never
disassemble or debug the apps, never read or copy other projects' code for the format, and
never decrypt or work around DRM. Vendor-generated samples stay in the gitignored
`corpora/` directory. They are not committed.

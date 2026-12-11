//! Fill stitches by operation colour: which stitch the embroidery export fills the shapes of
//! an operation with. The document has no field for it, so the choice is kept in the app
//! preferences under the operation's colour, which the document does keep; every operation of
//! that colour, in every document, is filled the same way.

use serde::{Deserialize, Serialize};
use stencilcraft_doc::canvas::{format_hex_color, parse_hex_color};
use stencilcraft_embroidery::{ColourFill, FillStitch};

/// The name stored for "leave the fill out".
const NO_FILL: &str = "none";

/// The fill of operations of one colour, as stored in the preferences.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmbroideryFill {
    /// The operation colour, canonical `#rrggbb`.
    pub colour: String,
    /// A fill stitch's name ([`FillStitch::name`]), or `none`.
    pub fill: String,
    /// Row spacing or cross size in millimetres; `None` is the stitch's own.
    #[serde(default)]
    pub spacing_mm: Option<f64>,
    /// Angle of the rows in degrees; `None` is level.
    #[serde(default)]
    pub angle_deg: Option<f64>,
}

/// What the Operation settings popover offers for an operation's fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillChoice {
    /// No entry: the export's standard fill.
    Standard,
    Stitch(FillStitch),
    /// The fills of these operations are left out.
    Leave,
}

impl FillChoice {
    pub const ALL: [FillChoice; 6] = [
        FillChoice::Standard,
        FillChoice::Stitch(FillStitch::Tatami),
        FillChoice::Stitch(FillStitch::SplitSatin),
        FillChoice::Stitch(FillStitch::Cross),
        FillChoice::Stitch(FillStitch::Open),
        FillChoice::Leave,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FillChoice::Standard => "Standard (tatami)",
            FillChoice::Stitch(FillStitch::Tatami) => "Tatami",
            FillChoice::Stitch(FillStitch::SplitSatin) => "Split satin",
            FillChoice::Stitch(FillStitch::Cross) => "Cross stitch",
            FillChoice::Stitch(FillStitch::Open) => "Open rows",
            FillChoice::Leave => "No fill",
        }
    }
}

impl EmbroideryFill {
    pub fn choice(&self) -> FillChoice {
        match FillStitch::parse(&self.fill) {
            Some(stitch) => FillChoice::Stitch(stitch),
            None if self.fill == NO_FILL => FillChoice::Leave,
            // A name this build does not know: the standard fill, not a refused export.
            None => FillChoice::Standard,
        }
    }
}

fn canonical(colour: &str) -> Option<String> {
    parse_hex_color(colour).map(format_hex_color)
}

/// The stored fill of operations coloured `colour`.
pub fn entry<'a>(fills: &'a [EmbroideryFill], colour: &str) -> Option<&'a EmbroideryFill> {
    let colour = canonical(colour)?;
    fills.iter().find(|fill| fill.colour == colour)
}

/// Stores `choice` for operations coloured `colour`; the standard choice removes the entry.
/// Returns whether anything changed.
pub fn set(
    fills: &mut Vec<EmbroideryFill>,
    colour: &str,
    choice: FillChoice,
    spacing_mm: Option<f64>,
    angle_deg: Option<f64>,
) -> bool {
    let Some(colour) = canonical(colour) else {
        return false;
    };
    let before = fills.clone();
    fills.retain(|fill| fill.colour != colour);
    let name = match choice {
        FillChoice::Standard => None,
        FillChoice::Stitch(stitch) => Some(stitch.name()),
        FillChoice::Leave => Some(NO_FILL),
    };
    if let Some(name) = name {
        fills.push(EmbroideryFill {
            colour,
            fill: name.to_string(),
            spacing_mm,
            angle_deg,
        });
    }
    *fills != before
}

/// The stored fills as the export takes them.
pub fn colour_fills(fills: &[EmbroideryFill]) -> Vec<ColourFill> {
    fills
        .iter()
        .filter_map(|fill| {
            let stitch = match fill.choice() {
                FillChoice::Standard => return None,
                FillChoice::Stitch(stitch) => Some(stitch),
                FillChoice::Leave => None,
            };
            Some(ColourFill {
                colour: fill.colour.clone(),
                fill: stitch,
                spacing_mm: fill.spacing_mm,
                angle_deg: fill.angle_deg,
            })
        })
        .collect()
}

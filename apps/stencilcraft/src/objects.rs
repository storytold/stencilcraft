//! Desktop object exchange. The native snapshot and the portable bundle are one clipboard write.
mod mask;
mod read;
mod write;

use crate::{StencilApp, i18n::t};
use craft_objects::model as co;
use craft_platform::clipboard::{PNG, SVG, Written};
use craft_ui::runtime::commands::{ClipItem, ClipboardHandle};
use kurbo::Affine;
use std::sync::Arc;
use stencilcraft_doc::{Document, GroupChild};
use stencilcraft_engine::{
    Command, Effect,
    document::{Clip, DocumentCommand, PasteMode},
};

const PT_PER_MM: f64 = 72. / 25.4;

/// Native linear gradients always span the path bounds along their axis.
fn gradient_axis(bounds: kurbo::Rect, radians: f64) -> (kurbo::Point, kurbo::Point) {
    let (sin, cos) = radians.sin_cos();
    let span = (bounds.width() * cos.abs() + bounds.height() * sin.abs()) / 2.;
    let delta = kurbo::Vec2::new(cos, sin) * span;
    (bounds.center() - delta, bounds.center() + delta)
}

fn limits() -> craft_objects::Limits {
    let mut limits = craft_objects::Limits::default();
    limits.nodes = 10_000;
    limits.anchors = 1_000_000;
    limits.decoded_bytes = 128 << 20;
    limits.bundle.expansion_bytes = 128 << 20;
    limits.bundle.compressed_asset_bytes = 64 << 20;
    limits.bundle.json_bytes = 32 << 20;
    limits
}

fn publish(handle: &ClipboardHandle, clip: Clip, svg: Option<String>) -> Result<(), String> {
    let data = write::encode(&clip)?;
    if data.len() as u64 > craft_platform::clipboard::ClipboardLimits::DEFAULT.app_bytes {
        return Err(t("The selection is too large for the clipboard."));
    }
    let mut items = vec![ClipItem::custom(craft_objects::MIME, data)];
    if let Some(svg) = svg {
        items.push(ClipItem::custom(SVG, svg.as_bytes()));
        items.push(ClipItem::Text(svg.into()));
    }
    if let [image] = clip.images() {
        let pixels = stencilcraft_raster::image_pixels(image).map_err(|e| e.to_string())?;
        let png = craft_raster_codecs::common::encode_png(&pixels).map_err(|e| e.to_string())?;
        items.push(ClipItem::custom(PNG, png));
    }
    match handle
        .copy(Some(Arc::new(clip)), &items)
        .map_err(|e| e.to_string())?
    {
        Written::Written => Ok(()),
        Written::Fenced => Err(t("The clipboard is unavailable during synthetic input.")),
    }
}

fn receive(handle: &ClipboardHandle) -> Result<(Clip, bool), String> {
    if let Some(native) = handle.own_copy::<Clip>() {
        return Ok(((*native).clone(), false));
    }
    let flavor = handle
        .read(&[craft_objects::MIME])
        .map_err(|e| e.to_string())?
        .ok_or_else(|| t("No Craft artwork on the clipboard."))?;
    read::decode(&flavor.data)
}

impl StencilApp {
    pub fn clipboard_copy(&mut self) {
        self.copy_objects(false);
    }
    pub fn clipboard_cut(&mut self) {
        self.copy_objects(true);
    }

    fn copy_objects(&mut self, cut: bool) {
        if let Err(reason) = self.try_copy_objects(cut) {
            self.status = reason;
        }
    }

    fn try_copy_objects(&mut self, cut: bool) -> Result<(), String> {
        let image_id = self
            .selected_image
            .filter(|_| self.selected_shapes.is_empty());
        let clip = if let Some(id) = image_id {
            let image = self
                .engine
                .doc
                .get_image(id)
                .ok_or_else(|| t("No selected image."))?;
            let mut doc = Document::default();
            doc.push_image(image.clone()).map_err(|e| e.to_string())?;
            Clip::artwork(doc).map_err(|e| e.to_string())?
        } else {
            if self.selected_shapes.is_empty() {
                return Ok(());
            }
            self.engine
                .clipboard_snapshot(&self.selected_shapes)
                .map_err(|e| e.to_string())?
        };
        if let Some(handle) = &self.object_clipboard {
            publish(
                handle,
                clip.clone(),
                if image_id.is_none() {
                    self.selection_svg()
                } else {
                    None
                },
            )?;
        }
        self.engine.use_clipboard(clip);
        if cut {
            // Do not remove anything until the destination accepted the copy.
            let command = if let Some(id) = image_id {
                Command::ImageRemove { id }
            } else {
                Command::Document(DocumentCommand::ClipboardCut {
                    ids: self.selected_shapes.clone(),
                })
            };
            self.run_command_result(command)
                .map_err(|e| e.to_string())?;
            if image_id.is_some() {
                self.selected_image = None;
                self.selected_images.clear();
            }
            self.retain_valid_selection();
        } else {
            self.status = "copied".into();
        }
        Ok(())
    }

    pub fn clipboard_paste(&mut self, mode: PasteMode) {
        let mut simplified = false;
        if let Some(handle) = &self.object_clipboard {
            match receive(handle) {
                Ok((clip, loss)) => {
                    self.engine.use_clipboard(clip);
                    simplified = loss;
                }
                Err(reason) => {
                    self.status = reason;
                    return;
                }
            }
        }
        let offset_mm = 80. * self.screen_px_mm();
        match self.run_command_result(Command::Document(DocumentCommand::ClipboardPaste {
            mode,
            offset_mm,
        })) {
            Ok(Effect::ShapesAdded { ids }) => {
                self.path_selection = Default::default();
                self.selected_image = None;
                self.selected_images.clear();
                self.select_exact(ids);
            }
            Ok(Effect::ImageAdded { id }) => {
                self.set_selection([]);
                self.selected_image = Some(id);
                self.selected_images = vec![id];
            }
            _ => return,
        }
        if simplified {
            self.status =
                t("Pasted compatible artwork. Some objects or styling were simplified or omitted.");
        }
    }
}

#[cfg(test)]
mod tests;

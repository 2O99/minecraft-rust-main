//! `ModulePackDisplay`: the resource packs in use.

use super::simple::{self, Java, Kind, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const SHOW_ALL: &str = "Show All Packs";

/// The Pack Display mod's own state: none.
pub struct PackDisplay;

/// A pack's name as the list shows it: its file name without `.zip`.
pub fn pack_name(file: &str) -> &str {
    file.strip_suffix(".zip").unwrap_or(file)
}

impl Kind for PackDisplay {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(SHOW_ALL, false)
                .desc("Show every active pack instead of only the top one.")
                .level(Level::Medium),
        );
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    /// The top pack (or all of them), "Default" with none.
    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        let packs = &v.info.resource_packs;
        if packs.is_empty() {
            return Ok(Some("Default".into()));
        }
        Ok(Some(if s.bool(SHOW_ALL) {
            packs
                .iter()
                .map(|p| pack_name(p))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            pack_name(&packs[packs.len() - 1]).to_string()
        }))
    }

    fn label(&mut self, _s: &Settings, v: &View<'_>) -> Java<String> {
        Ok(if v.info.resource_packs.len() > 1 {
            "Packs"
        } else {
            "Pack"
        }
        .into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModulePackDisplay()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::PACK_DISPLAY, "[Default]", PackDisplay);
    m.description = "Displays your active Resource Pack(s).";
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_names_lose_their_extension() {
        assert_eq!(pack_name("Blue 512x.zip"), "Blue 512x");
        assert_eq!(pack_name("folderpack"), "folderpack");
    }
}

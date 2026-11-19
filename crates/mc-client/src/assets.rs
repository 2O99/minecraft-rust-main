//! Locating the original game assets (`DefaultResourcePack` /
//! `ResourceManager`).
//!
//! The port never redistributes Mojang's assets. It reads them from an
//! `assets` directory supplied by the user: by default the reference source
//! tree next to this repository, or the directory named by the
//! `MC_ASSETS` environment variable. Paths are resource locations such as
//! `minecraft/textures/blocks/stone.png`.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// `ResourceLocation`: a resource domain and a path inside it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResourceLocation {
    pub domain: String,
    pub path: String,
}

impl ResourceLocation {
    /// `new ResourceLocation(domain, path)`.
    pub fn new(domain: &str, path: &str) -> Self {
        let domain = if domain.is_empty() {
            "minecraft"
        } else {
            domain
        };
        ResourceLocation {
            domain: domain.to_string(),
            path: path.to_string(),
        }
    }

    /// `new ResourceLocation(name)`: `domain:path`, where a missing (or
    /// one-letter) domain is `minecraft`.
    pub fn parse(name: &str) -> Self {
        let (mut domain, mut path) = ("minecraft", name);
        if let Some((before, after)) = name.split_once(':') {
            path = after;
            if before.chars().count() > 1 {
                domain = before;
            }
        }
        ResourceLocation {
            domain: domain.to_lowercase(),
            path: path.to_string(),
        }
    }

    /// The resource as [`Assets`] names it: `<domain>/<path>`.
    pub fn resource(&self) -> String {
        format!("{}/{}", self.domain, self.path)
    }
}

impl std::fmt::Display for ResourceLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.domain, self.path)
    }
}

/// A launcher asset index (`assets/indexes/<version>.json`): the resources
/// that ship outside the game jar (sounds, music, most languages), stored by
/// hash under `assets/objects/<xx>/<hash>`.
#[derive(Debug, Clone, Default)]
pub struct AssetIndex {
    objects: PathBuf,
    map: HashMap<String, String>,
}

impl AssetIndex {
    /// Load `<dir>/indexes/<version>.json`.
    pub fn load(dir: &Path, version: &str) -> Option<Self> {
        let text =
            std::fs::read_to_string(dir.join("indexes").join(format!("{version}.json"))).ok()?;
        let json: serde_json::Value = serde_json::from_str(&text).ok()?;
        let map = json
            .get("objects")?
            .as_object()?
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.get("hash")?.as_str()?.to_string())))
            .collect();
        Some(AssetIndex {
            objects: dir.join("objects"),
            map,
        })
    }

    /// The default launcher location (`%APPDATA%/.minecraft/assets` etc.).
    pub fn discover(version: &str) -> Option<Self> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(d) = std::env::var_os("MC_ASSET_INDEX_DIR") {
            dirs.push(d.into());
        }
        if let Some(d) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(d).join(".minecraft/assets"));
        }
        if let Some(h) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(&h).join(".minecraft/assets"));
            dirs.push(PathBuf::from(&h).join("Library/Application Support/minecraft/assets"));
        }
        dirs.into_iter().find_map(|d| Self::load(&d, version))
    }

    /// The object file for a resource such as `minecraft/sounds/random/click.ogg`.
    pub fn path(&self, resource: &str) -> Option<PathBuf> {
        let hash = self.map.get(resource)?;
        Some(self.objects.join(&hash[..2]).join(hash))
    }

    /// Resources under `prefix`, e.g. `minecraft/lang/`.
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let mut v: Vec<String> = self
            .map
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect();
        v.sort();
        v
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// A directory laid out as `<root>/<domain>/<path>` (the game jar's
/// resources), backed by the launcher's asset index for everything else.
#[derive(Debug, Clone)]
pub struct Assets {
    root: PathBuf,
    index: Option<AssetIndex>,
    /// The selected resource packs, highest priority first; they are
    /// searched before the jar resources (`SimpleReloadableResourceManager`
    /// with the packs layered over `DefaultResourcePack`).
    packs: Vec<crate::resource_packs::PackSource>,
}

impl Assets {
    /// Use `root` (the directory containing `minecraft/`).
    pub fn new(root: impl Into<PathBuf>) -> Option<Self> {
        let root = root.into();
        root.join("minecraft").is_dir().then_some(Self {
            root,
            index: None,
            packs: Vec::new(),
        })
    }

    /// Attach a launcher asset index for resources missing from `root`.
    pub fn with_index(mut self, index: Option<AssetIndex>) -> Self {
        self.index = index;
        self
    }

    pub fn index(&self) -> Option<&AssetIndex> {
        self.index.as_ref()
    }

    /// Search the usual places: `$MC_ASSETS`, `./assets`, the directory of
    /// the executable, and the Java reference tree beside the repository.
    pub fn discover() -> Option<Self> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(env) = std::env::var_os("MC_ASSETS") {
            candidates.push(env.into());
        }
        candidates.push("assets".into());
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.join("assets"));
            // target/<profile>/mc-client(.exe) → the repository root.
            for up in dir.ancestors().skip(2).take(2) {
                candidates.push(up.join("../Tellinq-CB-1.7.10/src/main/resources/assets"));
            }
        }
        candidates.push("../Tellinq-CB-1.7.10/src/main/resources/assets".into());
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../Tellinq-CB-1.7.10/src/main/resources/assets"),
        );
        candidates.into_iter().find_map(Self::new)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The filesystem path of a resource: the jar resources first, then
    /// the asset index. Missing resources map into the jar directory.
    pub fn path(&self, resource: &str) -> PathBuf {
        let local = self.root.join(resource);
        if local.is_file() {
            return local;
        }
        self.index
            .as_ref()
            .and_then(|i| i.path(resource))
            .filter(|p| p.is_file())
            .unwrap_or(local)
    }

    /// Layer resource packs over the default resources, highest priority
    /// first.
    pub fn set_packs(&mut self, packs: Vec<crate::resource_packs::PackSource>) {
        self.packs = packs;
    }

    /// The selected packs, highest priority first.
    pub fn packs(&self) -> &[crate::resource_packs::PackSource] {
        &self.packs
    }

    /// The pack `resource` comes from (`Config.getDefiningResourcePack`):
    /// its place in [`Assets::packs`], or `None` for the default resources.
    pub fn defining_pack(&self, resource: &str) -> Option<usize> {
        let inner = format!("assets/{resource}");
        self.packs.iter().position(|p| p.has(&inner))
    }

    pub fn exists(&self, resource: &str) -> bool {
        self.packs
            .iter()
            .any(|p| p.has(&format!("assets/{resource}")))
            || self.path(resource).is_file()
    }

    /// A resource from the first pack that has it, else the default
    /// resources.
    pub fn read(&self, resource: &str) -> io::Result<Vec<u8>> {
        let inner = format!("assets/{resource}");
        if let Some(b) = self.packs.iter().find_map(|p| p.read(&inner)) {
            return Ok(b);
        }
        std::fs::read(self.path(resource))
    }

    /// The `.mcmeta` that goes with `resource`
    /// (`FallbackResourceManager.getResource`): from the highest-priority
    /// pack that has one, searching no lower than the pack the resource
    /// itself comes from.
    pub fn metadata(&self, resource: &str) -> Option<Vec<u8>> {
        let inner = format!("assets/{resource}");
        let meta = format!("{inner}.mcmeta");
        let mut meta_pack = None;
        for p in &self.packs {
            if meta_pack.is_none() && p.has(&meta) {
                meta_pack = Some(p);
            }
            if p.has(&inner) {
                return meta_pack.and_then(|m| m.read(&meta));
            }
        }
        match meta_pack {
            Some(m) => m.read(&meta),
            None => std::fs::read(self.path(&format!("{resource}.mcmeta"))).ok(),
        }
    }

    /// The default resource pack only (`DefaultResourcePack`), ignoring
    /// selected packs — for things such as the default `pack.png`.
    pub fn read_default(&self, resource: &str) -> io::Result<Vec<u8>> {
        std::fs::read(self.path(resource))
    }

    /// Resources under `prefix` from both sources (e.g. `minecraft/lang/`).
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let mut v = self
            .index
            .as_ref()
            .map(|i| i.list(prefix))
            .unwrap_or_default();
        if let Ok(rd) = std::fs::read_dir(self.root.join(prefix)) {
            for e in rd.flatten() {
                if e.path().is_file() {
                    v.push(format!("{prefix}{}", e.file_name().to_string_lossy()));
                }
            }
        }
        v.sort();
        v.dedup();
        v
    }

    /// Decode a PNG resource as RGBA8.
    pub fn image(&self, resource: &str) -> Result<image::RgbaImage, AssetError> {
        let bytes = self
            .read(resource)
            .map_err(|e| AssetError::Io(resource.to_string(), e))?;
        image::load_from_memory(&bytes)
            .map(|i| i.to_rgba8())
            .map_err(|e| AssetError::Image(resource.to_string(), e))
    }

    /// `minecraft/textures/blocks`.
    pub fn blocks_dir(&self) -> PathBuf {
        self.path("minecraft/textures/blocks")
    }

    /// Load `textures/colormap/<name>.png` as a biome [`Colormap`].
    pub fn colormap(&self, name: &str) -> Result<mc_world::biome::Colormap, AssetError> {
        let resource = format!("minecraft/textures/colormap/{name}.png");
        let img = self.image(&resource)?;
        let pixels: Vec<u32> = img
            .pixels()
            .map(|p| (p.0[0] as u32) << 16 | (p.0[1] as u32) << 8 | p.0[2] as u32)
            .collect();
        mc_world::biome::Colormap::new(pixels).ok_or(AssetError::BadSize(resource))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("cannot read {0}: {1}")]
    Io(String, io::Error),
    #[error("cannot decode {0}: {1}")]
    Image(String, image::ImageError),
    #[error("{0} has the wrong size")]
    BadSize(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_the_reference_assets() {
        let Some(a) = Assets::discover() else {
            eprintln!("skipping: no assets directory");
            return;
        };
        assert!(a.exists("minecraft/textures/blocks/stone.png"));
        let grass = a.colormap("grass").unwrap();
        // Plains grass colour, as computed by ColorizerGrass.
        let c = grass.get(0.8, 0.4);
        assert_ne!(c, 0);
    }

    #[test]
    fn asset_index_maps_resources_to_objects() {
        let dir = std::env::temp_dir().join(format!("mc-index-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("indexes")).unwrap();
        std::fs::create_dir_all(dir.join("objects/ab")).unwrap();
        std::fs::write(
            dir.join("indexes/test.json"),
            r#"{"objects": {"minecraft/lang/pt_BR.lang": {"hash": "ab12", "size": 3}}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("objects/ab/ab12"), "x=y").unwrap();
        let i = AssetIndex::load(&dir, "test").unwrap();
        assert_eq!(i.len(), 1);
        assert_eq!(
            i.path("minecraft/lang/pt_BR.lang").unwrap(),
            dir.join("objects/ab/ab12")
        );
        assert_eq!(
            i.list("minecraft/lang/"),
            vec!["minecraft/lang/pt_BR.lang".to_string()]
        );
        if let Some(a) = Assets::discover() {
            let a = a.with_index(Some(i));
            assert_eq!(a.read("minecraft/lang/pt_BR.lang").unwrap(), b"x=y");
            assert!(
                a.list("minecraft/lang/")
                    .contains(&"minecraft/lang/en_US.lang".to_string())
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_directories_without_a_domain() {
        assert!(Assets::new(std::env::temp_dir().join("definitely-not-assets")).is_none());
    }
}

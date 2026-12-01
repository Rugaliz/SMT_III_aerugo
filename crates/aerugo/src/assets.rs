//! The game's asset bundles, opened on first use.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use aerugo_ui::Prefab;
use aerugo_unity::{Archive, ReadOpts};
use anyhow::{Context, Result, bail};

/// The game's scene and the files its objects refer to.
const SCENE: &str = "level1";
const SCENE_FILES: [&str; 3] = [SCENE, "sharedassets1.assets", "globalgamemanagers.assets"];

#[derive(Debug)]
pub struct Assets {
    game: PathBuf,
    dir: PathBuf,
    bundles: HashMap<String, Rc<Archive>>,
}

impl Assets {
    /// `game` is the installation directory.
    pub fn new(game: &Path) -> Self {
        Self {
            game: game.to_path_buf(),
            dir: game.join("smt3hd_Data/StreamingAssets/PC"),
            bundles: HashMap::new(),
        }
    }

    /// The installation directory.
    pub fn game(&self) -> &Path {
        &self.game
    }

    pub fn bundle(&mut self, name: &str) -> Result<&Archive> {
        if !self.bundles.contains_key(name) {
            let ar = Archive::open(&self.dir.join(name)).with_context(|| format!("bundle {name}"))?;
            self.bundles.insert(name.to_string(), Rc::new(ar));
        }
        Ok(&self.bundles[name])
    }

    /// Bundle `name`, to keep.
    pub fn shared_bundle(&mut self, name: &str) -> Result<Rc<Archive>> {
        self.bundle(name)?;
        Ok(self.bundles[name].clone())
    }

    /// The bundle holding serialized file `file`, and the file's index in it: one that is open, or one that those
    /// refer to.
    pub fn bundle_of(&mut self, file: &str) -> Option<(String, usize)> {
        let node = |ar: &Archive| ar.bundle.nodes.iter().position(|n| n.path == file);
        if let Some(found) = self.bundles.iter().find_map(|(name, ar)| Some((name.clone(), node(ar)?))) {
            return Some(found);
        }
        let names: BTreeSet<String> = self.bundles.values().flat_map(|ar| ar.dependencies.clone()).collect();
        for name in names {
            if self.bundles.contains_key(&name) {
                continue;
            }
            if let Some(n) = self.bundle(&name).inspect_err(|e| log::warn!("{e:#}")).ok().and_then(node) {
                return Some((name, n));
            }
        }
        None
    }

    /// The bytes of file `path` (as stored, e.g. `dds3data/event/e601/e601.bf.bytes`) in bundle `bundle`.
    pub fn file_bytes(&mut self, bundle: &str, path: &str) -> Result<Vec<u8>> {
        let want = format!("assets/assetbundle/assetdata/{path}").to_lowercase();
        let ar = self.bundle(bundle)?;
        let (_, r) = ar
            .container
            .iter()
            .find(|(p, _)| p.to_lowercase() == want)
            .with_context(|| format!("no file {path} in bundle {bundle}"))?;
        let opts = ReadOpts { max_array: 0, max_bytes: 0, max_string: usize::MAX };
        let (class, v, raw) = ar.read(*r, opts)?;
        if class != "TextAsset" {
            bail!("{path} is a {class}, not a text asset");
        }
        let script = &v["m_Script"];
        if let Some(s) = script.as_str() {
            return Ok(s.as_bytes().to_vec());
        }
        let off = script["$off"].as_u64().context("text asset data offset")? as usize;
        let len = script["$bytes"].as_u64().context("text asset data length")? as usize;
        raw.get(off..off + len).map(<[u8]>::to_vec).context("text asset data out of range")
    }

    /// The container path and object of the file `path` (any extension) in bundle `bundle`.
    pub fn find_file(&mut self, bundle: &str, path: &str, extension: &str) -> Option<aerugo_unity::ObjRef> {
        let want = format!("assets/assetbundle/assetdata/{path}.{extension}").to_lowercase();
        let ar = self.bundle(bundle).ok()?;
        ar.container.iter().find(|(p, _)| p.to_lowercase() == want).map(|(_, r)| *r)
    }

    /// The object stored as file `path` (with its extension) in bundle `bundle`.
    pub fn object(&mut self, bundle: &str, path: &str) -> Result<serde_json::Value> {
        let want = format!("assets/assetbundle/assetdata/{path}").to_lowercase();
        let ar = self.bundle(bundle)?;
        let found = ar.container.iter().find(|(p, _)| p.to_lowercase() == want);
        let (_, r) = found.with_context(|| format!("no file {path} in bundle {bundle}"))?;
        let opts = ReadOpts { max_array: usize::MAX, max_bytes: 0, max_string: usize::MAX };
        Ok(ar.read(*r, opts)?.1)
    }

    /// Downloadable content `n` is installed. (The original also asks the store for it.)
    pub fn downloaded(&self, n: i32) -> bool {
        self.game.join(format!("dlc/{n}")).is_dir()
    }

    /// The object at `path` of the game's scene (its parents' names first, from the canvas on).
    pub fn scene_prefab(&mut self, path: &[&str]) -> Result<Prefab> {
        if !self.bundles.contains_key(SCENE) {
            let dir = self.game.join("smt3hd_Data");
            let ar = Archive::loose(&dir, &SCENE_FILES, self.bundle("common")?).context("scene")?;
            self.bundles.insert(SCENE.to_string(), Rc::new(ar));
        }
        Prefab::load_scene_object(&self.bundles[SCENE], SCENE, 0, path)
    }

    /// The prefab `name` in folder `dir` of bundle `bundle`.
    pub fn prefab(&mut self, bundle: &str, dir: &str, name: &str) -> Result<Prefab> {
        let path = format!("Assets/AssetBundle/AssetData/{dir}/{name}.prefab");
        let ar = self.bundle(bundle)?;
        Prefab::load(ar, bundle, &path)
    }
}

//! The game's asset bundles, opened on first use.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use aerugo_ui::Prefab;
use aerugo_unity::{Archive, ReadOpts};
use anyhow::{Context, Result, bail};

/// The game's scene and the files its objects refer to.
const SCENE: &str = "level1";
/// The file with the plain shapes the engine brings along.
const ENGINE_MESHES: &str = "unity default resources";
/// What surrounds the scene, baked into it, among its objects.
const SURROUNDINGS: i64 = 1;
const SCENE_FILES: [&str; 3] = [SCENE, "sharedassets1.assets", "globalgamemanagers.assets"];

#[derive(Debug)]
pub struct Assets {
    game: PathBuf,
    dir: PathBuf,
    bundles: HashMap<String, Open>,
    /// Counts up with every use of a bundle.
    uses: u64,
    /// The bundles the files of closed ones are in.
    closed: HashMap<String, String>,
    /// The bundles that any opened so far refer to.
    referred: BTreeSet<String>,
}

/// An open bundle and when it was last used.
#[derive(Debug)]
struct Open {
    archive: Rc<Archive>,
    used: u64,
}

/// Bundles are closed, the longest unused first, when those open hold more than this (bytes, unpacked).
const MOST_OPEN: usize = 1 << 30;
/// These stay open: nearly everything refers to the first, and the others are not bundles.
const STAY_OPEN: [&str; 3] = ["common", ENGINE_MESHES, SCENE];

/// Between the names of two bundles taken as one.
pub const JOINED: char = '+';

impl Assets {
    /// `game` is the installation directory.
    pub fn new(game: &Path) -> Self {
        Self {
            game: game.to_path_buf(),
            dir: game.join("smt3hd_Data/StreamingAssets/PC"),
            bundles: HashMap::new(),
            uses: 0,
            closed: HashMap::new(),
            referred: BTreeSet::new(),
        }
    }

    /// The installation directory.
    pub fn game(&self) -> &Path {
        &self.game
    }

    pub fn bundle(&mut self, name: &str) -> Result<&Archive> {
        if let Some((first, second)) = name.split_once(JOINED).filter(|_| !self.bundles.contains_key(name)) {
            let (first, second) = (self.shared_bundle(first)?, self.shared_bundle(second)?);
            self.open(name, Archive::joined(&first, &second));
        }
        if !self.bundles.contains_key(name) {
            let ar = Archive::open(&self.dir.join(name)).with_context(|| format!("bundle {name}"))?;
            self.open(name, ar);
        }
        self.uses += 1;
        let open = self.bundles.get_mut(name).context("bundle closed")?;
        open.used = self.uses;
        Ok(&open.archive)
    }

    /// Keep `archive` open as `name`, closing others that have not been used for long.
    fn open(&mut self, name: &str, archive: Archive) {
        self.uses += 1;
        self.referred.extend(archive.dependencies.iter().cloned());
        self.bundles.insert(name.to_string(), Open { archive: Rc::new(archive), used: self.uses });
        let size = |o: &Open| o.archive.bundle.data.len();
        let mut total: usize = self.bundles.values().map(size).sum();
        while total > MOST_OPEN {
            let unused = |(n, o): &(&String, &Open)| {
                *n != name && !STAY_OPEN.contains(&n.as_str()) && Rc::strong_count(&o.archive) == 1
            };
            let Some(oldest) = self.bundles.iter().filter(unused).min_by_key(|b| b.1.used) else { break };
            let oldest = oldest.0.clone();
            let Some(o) = self.bundles.remove(&oldest) else { break };
            total -= size(&o);
            log::debug!("bundle {oldest} closed, {} MB open", total >> 20);
            self.closed.extend(o.archive.bundle.nodes.iter().map(|n| (n.path.clone(), oldest.clone())));
        }
    }

    /// Bundle `name`, to keep.
    pub fn shared_bundle(&mut self, name: &str) -> Result<Rc<Archive>> {
        self.bundle(name)?;
        Ok(self.bundles[name].archive.clone())
    }

    /// The bundle holding serialized file `file`, and the file's index in it: one that is open, or one that those
    /// refer to.
    pub fn bundle_of(&mut self, file: &str) -> Option<(String, usize)> {
        if file == ENGINE_MESHES && !self.bundles.contains_key(file) {
            let dir = self.game.join("smt3hd_Data/Resources");
            match self.bundle("common").and_then(|trees| Archive::loose(&dir, &[ENGINE_MESHES], trees)) {
                Ok(ar) => self.open(file, ar),
                Err(e) => log::warn!("{file}: {e:#}"),
            }
        }
        let node = |ar: &Archive| ar.bundle.nodes.iter().position(|n| n.path == file);
        if let Some(found) = self.bundles.iter().find_map(|(name, o)| Some((name.clone(), node(&o.archive)?)))
        {
            return Some(found);
        }
        if let Some(name) = self.closed.get(file).cloned() {
            let n = self.bundle(&name).inspect_err(|e| log::warn!("{e:#}")).ok().and_then(node)?;
            return Some((name, n));
        }
        let names = self.referred.clone();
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

    fn scene(&mut self) -> Result<Rc<Archive>> {
        if !self.bundles.contains_key(SCENE) {
            let dir = self.game.join("smt3hd_Data");
            let ar = Archive::loose(&dir, &SCENE_FILES, self.bundle("common")?).context("scene")?;
            self.open(SCENE, ar);
        }
        Ok(self.bundles[SCENE].archive.clone())
    }

    /// The cube of what surrounds the game's scene.
    pub fn surroundings(&mut self) -> Result<aerugo_unity::Texture2D> {
        self.scene()?.texture2d(aerugo_unity::ObjRef { node: 0, path_id: SURROUNDINGS })
    }

    /// The object at `path` of the game's scene (its parents' names first, from the canvas on).
    pub fn scene_prefab(&mut self, path: &[&str]) -> Result<Prefab> {
        let scene = self.scene()?;
        Prefab::load_scene_object(&scene, SCENE, 0, path)
    }

    /// The prefab `name` in folder `dir` of bundle `bundle`.
    pub fn prefab(&mut self, bundle: &str, dir: &str, name: &str) -> Result<Prefab> {
        let path = format!("Assets/AssetBundle/AssetData/{dir}/{name}.prefab");
        let ar = self.bundle(bundle)?;
        Prefab::load(ar, bundle, &path)
    }
}

//! Typefaces that the user drops in the fonts folder, registered while Koi runs so that
//! the interface can draw with them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use slint::fontique_012::fontique::{Blob, Collection};
use slint::fontique_012::shared_collection;

/// Extensions of the files that hold typefaces.
const EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];

/// The fonts folder and the families read from each of its files.
pub struct Fonts {
    folder: PathBuf,
    loaded: BTreeMap<PathBuf, Vec<String>>,
}

impl Fonts {
    /// Creates the folder if it is missing and registers what it holds.
    pub fn open(folder: PathBuf) -> Self {
        let _ = fs::create_dir_all(&folder);
        let mut fonts: Self = Self {
            folder,
            loaded: BTreeMap::new(),
        };
        fonts.refresh();
        fonts
    }

    /// Where the user puts the files.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Registers the files added since the last look and forgets the removed ones.
    pub fn refresh(&mut self) {
        let files: Vec<PathBuf> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry: fs::DirEntry| entry.path())
            .filter(|path: &PathBuf| is_font(path))
            .collect();
        self.loaded
            .retain(|path: &PathBuf, _: &mut Vec<String>| files.contains(path));
        for file in files {
            if !self.loaded.contains_key(&file)
                && let Ok(data) = fs::read(&file)
            {
                self.loaded.insert(file, register(data));
            }
        }
    }

    /// Names of the families in the folder, in alphabetical order.
    pub fn families(&self) -> Vec<String> {
        let mut names: Vec<String> = self.loaded.values().flatten().cloned().collect();
        names.sort();
        names.dedup();
        names
    }
}

/// Whether the file is one of the kinds that hold typefaces.
fn is_font(path: &Path) -> bool {
    path.extension().is_some_and(|extension: &std::ffi::OsStr| {
        EXTENSIONS
            .iter()
            .any(|known: &&str| extension.eq_ignore_ascii_case(known))
    })
}

/// Makes the fonts in the data of a file available and returns the names of their families.
fn register(data: Vec<u8>) -> Vec<String> {
    let mut collection: Collection = shared_collection();
    let families: Vec<_> = collection.register_fonts(Blob::new(Arc::new(data)), None);
    families
        .into_iter()
        .filter_map(|(family, _)| collection.family_name(family).map(str::to_string))
        .collect()
}

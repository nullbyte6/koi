//! Color themes: those that come with Koi and those of the themes folder, written as the
//! color schemes of Windows Terminal are.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// The colors that a theme gives to the window.
#[derive(Clone)]
pub struct Theme {
    pub name: String,
    pub background: Rgb,
    pub surface: Rgb,
    pub foreground: Rgb,
}

/// What Koi reads from the file of a theme, with each color as `#rrggbb`.
#[derive(Deserialize)]
struct Scheme {
    name: Option<String>,
    background: String,
    foreground: String,
}

/// The themes that come with Koi: name, background, surface and foreground.
const INCLUDED: [(&str, u32, u32, u32); 22] = [
    ("Catppuccin Latte", 0xeff1f5, 0xe6e9ef, 0x4c4f69),
    ("Catppuccin Frappé", 0x303446, 0x292c3c, 0xc6d0f5),
    ("Catppuccin Macchiato", 0x24273a, 0x1e2030, 0xcad3f5),
    ("Catppuccin Mocha", 0x1e1e2e, 0x313244, 0xcdd6f4),
    ("Dracula", 0x282a36, 0x343746, 0xf8f8f2),
    ("Everforest Dark", 0x2d353b, 0x343f44, 0xd3c6aa),
    ("GitHub Dark", 0x0d1117, 0x151b23, 0xf0f6fc),
    ("GitHub Dark Dimmed", 0x212830, 0x262c36, 0xd1d7e0),
    ("GitHub Light", 0xffffff, 0xf6f8fa, 0x1f2328),
    ("GitHub Light Dimmed", 0xeff2f5, 0xe6eaef, 0x1f2328),
    ("Gruvbox Dark", 0x282828, 0x3c3836, 0xebdbb2),
    ("Gruvbox Light", 0xfbf1c7, 0xebdbb2, 0x3c3836),
    ("Kanagawa", 0x1f1f28, 0x2a2a37, 0xdcd7ba),
    ("Monokai", 0x272822, 0x34352f, 0xf8f8f2),
    ("Nord", 0x2e3440, 0x3b4252, 0xd8dee9),
    ("One Dark", 0x282c34, 0x31353f, 0xabb2bf),
    ("Rosé Pine", 0x191724, 0x1f1d2e, 0xe0def4),
    ("Rosé Pine Dawn", 0xfaf4ed, 0xf2e9e1, 0x575279),
    ("Solarized Dark", 0x002b36, 0x073642, 0x93a1a1),
    ("Solarized Light", 0xfdf6e3, 0xeee8d5, 0x586e75),
    ("Tokyo Night", 0x1a1b26, 0x24283b, 0xc0caf5),
    ("Tokyo Night Storm", 0x24283b, 0x2f344d, 0xc0caf5),
];

/// The included themes followed by those of the themes folder of `data`, which is created
/// if missing.
pub fn load(data: &Path) -> Vec<Theme> {
    let mut themes: Vec<Theme> = INCLUDED
        .iter()
        .map(
            |&(name, background, surface, foreground): &(&str, u32, u32, u32)| Theme {
                name: name.to_string(),
                background: rgb(background),
                surface: rgb(surface),
                foreground: rgb(foreground),
            },
        )
        .collect();
    let folder: PathBuf = data.join("themes");
    if let Err(error) = std::fs::create_dir_all(&folder) {
        eprintln!("Koi could not create the themes folder: {error}");
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry: std::fs::DirEntry| entry.path())
        .filter(|path: &PathBuf| {
            path.extension()
                .is_some_and(|kind: &std::ffi::OsStr| kind == "json")
        })
        .collect();
    paths.sort();
    for path in paths {
        match read(&path) {
            Some(theme) if themes.iter().all(|known: &Theme| known.name != theme.name) => {
                themes.push(theme);
            }
            Some(_) => {}
            None => eprintln!("Koi could not read the theme {}", path.display()),
        }
    }
    themes
}

/// The theme of a file, named after the file when it does not say its name.
fn read(path: &Path) -> Option<Theme> {
    let scheme: Scheme = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let background: Rgb = parse(&scheme.background)?;
    let foreground: Rgb = parse(&scheme.foreground)?;
    let name: String = match scheme.name {
        Some(name) => name,
        None => path.file_stem()?.to_string_lossy().into_owned(),
    };
    Some(Theme {
        name,
        background,
        surface: std::array::from_fn(|channel: usize| {
            let mixed: u16 = u16::from(background[channel]) * 15 + u16::from(foreground[channel]);
            (mixed / 16) as u8
        }),
        foreground,
    })
}

/// A color written as `#rrggbb`.
fn parse(text: &str) -> Option<Rgb> {
    let digits: &str = text
        .strip_prefix('#')
        .filter(|digits: &&str| digits.len() == 6)?;
    u32::from_str_radix(digits, 16).ok().map(rgb)
}

/// The color of a number written as `0xrrggbb`.
fn rgb(number: u32) -> Rgb {
    let [_, red, green, blue]: [u8; 4] = number.to_be_bytes();
    [red, green, blue]
}

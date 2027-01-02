//! Compiles the interface, packs the voice folder and draws the application icon with the accent color that the
//! interface shows.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

/// Color of the icon template that the accent of Windows replaces.
const PLACEHOLDER: &str = "#ff7a6e";

/// Accent used when Windows does not tell its own.
const DEFAULT_ACCENT: &str = "#0078d4";

/// Color whose lightness the interface gives the accent on a dark theme.
const LIGHTNESS_REFERENCE: [u8; 3] = [0x60, 0xcd, 0xff];

/// Side of the logo that the notifications show, in pixels.
const LOGO_SIDE: u32 = 256;

/// Generates the Rust bindings for the main window, with the translations bundled in,
/// the list of files of the voice and the application icon.
fn main() {
    let interface: PathBuf = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .expect("Cargo sets the source folder")
        .join("ui");
    let configuration: slint_build::CompilerConfiguration =
        reef_build::configuration_with_host(&interface)
            .with_bundled_translations("translations")
            .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", configuration)
        .expect("the Slint interface must compile");
    pack_voice();
    let manifest: reef_build::Manifest = describe_app();
    create_icon(&manifest.icon);
}

/// Reads `reef.toml` and hands the name, the executable and the repository of Koi to its
/// code, which reads them with `env!`.
fn describe_app() -> reef_build::Manifest {
    let folder: PathBuf = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .expect("Cargo sets the source folder");
    let manifest: reef_build::Manifest =
        reef_build::Manifest::read(&folder).expect("reef.toml must describe Koi");
    println!("cargo:rerun-if-changed={}", reef_build::FILE_NAME);
    println!("cargo:rustc-env=REEF_NAME={}", manifest.name);
    println!("cargo:rustc-env=REEF_EXECUTABLE={}", manifest.executable);
    println!("cargo:rustc-env=REEF_REPOSITORY={}", manifest.repository);
    manifest
}

/// Writes the list of the files of the voice folder with their contents, so that an
/// installed Koi can write the folder without its sources.
fn pack_voice() {
    let root: PathBuf = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .expect("Cargo sets the source folder")
        .join("voice");
    let mut files: Vec<PathBuf> = Vec::new();
    collect_files(&root, &mut files);
    files.sort();
    let entries: String = files
        .iter()
        .map(|file: &PathBuf| {
            let name: String = file
                .strip_prefix(&root)
                .expect("the file is inside the voice folder")
                .to_string_lossy()
                .replace('\\', "/");
            format!("    ({name:?}, include_bytes!({:?})),\n", file.display())
        })
        .collect();
    let list: String = format!(
        "/// Files of the voice folder, by their paths inside it.\n\
         const VOICE_FILES: &[(&str, &[u8])] = &[\n{entries}];\n"
    );
    let folder: PathBuf = std::env::var_os("OUT_DIR")
        .expect("Cargo sets the output folder")
        .into();
    write(&folder.join("voice_files.rs"), list.as_bytes());
}

/// Adds to `files` every file under `folder`, leaving out what Python compiles.
fn collect_files(folder: &Path, files: &mut Vec<PathBuf>) {
    let entries: std::fs::ReadDir =
        std::fs::read_dir(folder).expect("the voice folder must be readable");
    for entry in entries {
        let path: PathBuf = entry.expect("the voice folder must be readable").path();
        if !path.is_dir() {
            files.push(path);
        } else if !path.ends_with("__pycache__") {
            collect_files(&path, files);
        }
    }
}

/// Writes the icon for the window and embeds it in the executable.
///
/// The script watches a file that never exists, so that every build reads the accent again.
fn create_icon(icon: &Path) {
    println!("cargo:rerun-if-changed=accent-color-of-windows");
    let template: String = std::fs::read_to_string(icon).expect("the icon template must exist");
    let drawing: String = template.replace(PLACEHOLDER, &shown_accent(&accent_color()));
    let folder: PathBuf = std::env::var_os("OUT_DIR")
        .expect("Cargo sets the output folder")
        .into();
    write(&folder.join("icon.svg"), drawing.as_bytes());
    write(&folder.join("icon.png"), &png(&parse(&drawing), LOGO_SIDE));
    reef_build::embed_icon(&drawing);
}

/// Writes a generated file.
fn write(path: &Path, content: &[u8]) {
    std::fs::write(path, content).expect("the output folder must be writable");
}

/// Accent color of Windows as `#rrggbb`, taken from where the interface takes it.
fn accent_color() -> String {
    let answer: Option<Output> = Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\DWM"])
        .args(["/v", "ColorizationColor"])
        .output()
        .ok();
    answer
        .and_then(|output: Output| {
            let text: String = String::from_utf8_lossy(&output.stdout).into_owned();
            let value: &str = text.split_whitespace().last()?.strip_prefix("0x")?;
            let color: u32 = u32::from_str_radix(value, 16).ok()?;
            Some(format!("#{:06x}", color & 0x00ff_ffff))
        })
        .unwrap_or_else(|| DEFAULT_ACCENT.to_string())
}

/// The accent as the interface draws it on a dark theme: the chroma and hue of the
/// accent of Windows with the lightness of the reference color, in the Oklab space.
fn shown_accent(accent: &str) -> String {
    let channel = |start: usize| -> u8 {
        accent
            .get(start..start + 2)
            .and_then(|digits: &str| u8::from_str_radix(digits, 16).ok())
            .unwrap_or(0)
    };
    let [_, a, b]: [f32; 3] = to_oklab([channel(1), channel(3), channel(5)]);
    let [lightness, _, _]: [f32; 3] = to_oklab(LIGHTNESS_REFERENCE);
    let [red, green, blue]: [u8; 3] = from_oklab([lightness, a, b]);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Oklab coordinates of an sRGB color.
fn to_oklab(color: [u8; 3]) -> [f32; 3] {
    let [red, green, blue]: [f32; 3] = color.map(|channel: u8| {
        let value: f32 = f32::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    let long: f32 = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let medium: f32 = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short: f32 = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    [
        0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
    ]
}

/// sRGB color of some Oklab coordinates, clipped to what a screen can show.
fn from_oklab([lightness, a, b]: [f32; 3]) -> [u8; 3] {
    let long: f32 = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let medium: f32 = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let short: f32 = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short,
        -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_38 * short,
        -0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short,
    ]
    .map(|linear: f32| {
        let value: f32 = if linear <= 0.003_130_8 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

/// The drawing ready to be rendered.
fn parse(drawing: &str) -> Tree {
    Tree::from_str(drawing, &Options::default()).expect("the icon template must be valid SVG")
}

/// The drawing as a square PNG image.
fn png(tree: &Tree, side: u32) -> Vec<u8> {
    let mut pixmap: Pixmap = Pixmap::new(side, side).expect("the icon sides are not zero");
    let scale: f32 = side as f32 / tree.size().width();
    resvg::render(
        tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().expect("the icon must encode as PNG")
}

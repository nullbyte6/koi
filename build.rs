//! Compiles the interface and draws the application icon with the accent color of Windows.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

/// Color of the icon template that the accent of Windows replaces.
const PLACEHOLDER: &str = "#ff7a6e";

/// Accent used when Windows does not tell its own.
const DEFAULT_ACCENT: &str = "#0078d4";

/// Sides of the images stored in the icon, in pixels.
const ICON_SIDES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

/// Generates the Rust bindings for the main window, with the translations bundled in,
/// and the application icon.
fn main() {
    let configuration: slint_build::CompilerConfiguration =
        slint_build::CompilerConfiguration::new()
            .with_bundled_translations("translations")
            .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", configuration)
        .expect("the Slint interface must compile");
    create_icon();
}

/// Writes the icon for the window and embeds it in the executable.
///
/// The script watches a file that never exists, so that every build reads the accent again.
fn create_icon() {
    println!("cargo:rerun-if-changed=accent-color-of-windows");
    let template: String =
        std::fs::read_to_string("assets/icon.svg").expect("the icon template must exist");
    let drawing: String = template.replace(PLACEHOLDER, &accent_color());
    let folder: PathBuf = std::env::var_os("OUT_DIR")
        .expect("Cargo sets the output folder")
        .into();
    let icon: PathBuf = folder.join("icon.ico");
    write(&folder.join("icon.svg"), drawing.as_bytes());
    write(&icon, &icon_file(&drawing));
    winresource::WindowsResource::new()
        .set_icon(
            icon.to_str()
                .expect("the output folder must be valid UTF-8"),
        )
        .compile()
        .expect("the application icon must be embedded");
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

/// Content of an ICO file holding the drawing at every size.
fn icon_file(drawing: &str) -> Vec<u8> {
    let tree: Tree =
        Tree::from_str(drawing, &Options::default()).expect("the icon template must be valid SVG");
    let images: Vec<Vec<u8>> = ICON_SIDES
        .iter()
        .map(|side: &u32| png(&tree, *side))
        .collect();

    let mut file: Vec<u8> = [0_u16, 1, ICON_SIDES.len() as u16]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut offset: usize = 6 + 16 * ICON_SIDES.len();
    for (side, image) in ICON_SIDES.iter().zip(&images) {
        let side: u8 = u8::try_from(*side).unwrap_or(0);
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend((image.len() as u32).to_le_bytes());
        file.extend((offset as u32).to_le_bytes());
        offset += image.len();
    }
    file.extend(images.into_iter().flatten());
    file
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

//! Compiles the Slint interface into Rust code at build time.

/// Generates the Rust bindings for the main window.
fn main() {
    slint_build::compile("ui/app.slint").expect("the Slint interface must compile");
}

//! Compiles the Slint interface into Rust code at build time.

/// Generates the Rust bindings for the main window, with the translations bundled in.
fn main() {
    let configuration: slint_build::CompilerConfiguration =
        slint_build::CompilerConfiguration::new()
            .with_bundled_translations("translations")
            .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", configuration)
        .expect("the Slint interface must compile");
}

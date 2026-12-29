@echo off
echo "Building the binary (release)"
cargo build --release

echo "Installing the binary into PATH"
cargo install --path . --locked
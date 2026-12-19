#![allow(clippy::result_large_err)]
//! Standalone `glaze-mcp` binary. Equivalent to `glaze mcp`.

fn main() {
    if let Err(e) = glaze_mcp::serve_stdio() {
        eprintln!("glaze-mcp: {e}");
        std::process::exit(1);
    }
}

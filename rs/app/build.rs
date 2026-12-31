//! Night task 14: embed the app icon into the PE resources so Explorer,
//! the taskbar and Alt+Tab show the Yozora logo instead of the default
//! exe glyph. `set_window_icon()` in main.rs covers the title bar and
//! taskbar at runtime, but the file icon in Explorer comes from the
//! resource — the C# build never had it either (no /win32icon in
//! source/build.cmd).

fn main() {
    let mut res = winresource::WindowsResource::new();
    res.set_icon("ui/logo.ico");
    if let Err(e) = res.compile() {
        // Never fail the build over cosmetics; surface it as a warning.
        println!("cargo:warning=icon embed failed: {e}");
    }
}
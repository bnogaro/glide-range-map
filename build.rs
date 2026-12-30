//! Gives the window's program its icon and version on Windows.

fn main() {
    println!("cargo::rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "Glide Range Map")
        .set("FileDescription", "Glide Range Map")
        .compile()
        .expect("the icon and version of the program");
}

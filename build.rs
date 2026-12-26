fn main() {
    println!("cargo:rerun-if-changed=assets/workspace.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/workspace.ico")
        .set("FileDescription", "RustWorkspace")
        .set("ProductName", "RustWorkspace")
        .compile()
        .expect("Windows SDK resource compiler");
}

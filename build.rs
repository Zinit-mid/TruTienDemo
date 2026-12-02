fn main() {
    println!("cargo:rerun-if-changed=assets/studio.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/studio.ico")
            .set("ProductName", "Game Asset Studio")
            .set("FileDescription", "Game Asset Studio")
            .compile()
            .expect("Gắn biểu tượng Windows");
    }
}

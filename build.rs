fn main() {
    println!("cargo:rerun-if-changed=lumo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        winresource::WindowsResource::new()
            .set_icon("lumo.ico")
            .set("ProductName", "Lumo")
            .set("FileDescription", "Lumo • Transfert local")
            .compile()
            .unwrap();
    }
}

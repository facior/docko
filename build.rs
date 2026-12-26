fn main() {
    println!("cargo:rerun-if-changed=ikona/dock.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("ikona/dock.ico").set("FileDescription", "Docko").set("ProductName", "Docko");
    r.compile().expect("zasoby programu");
}

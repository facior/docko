fn main() {
    // system libraries only from System32: the installer runs as administrator from Downloads, where anyone can leave a file
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // this one brings another library along before the program starts, so it is loaded only when it is needed
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:powrprof.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rerun-if-changed=ikona/dock.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("ikona/dock.ico").set("FileDescription", "Docko").set("ProductName", "Docko");
    r.compile().expect("zasoby programu");
}

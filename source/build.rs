fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "Compiler Pro");
        res.set("FileDescription", "Compiler Pro v2.3.1 - Portable C & C++ IDE by Akash Dapke");
        res.set("CompanyName", "Akash Dapke");
        res.set("LegalCopyright", "Made with love by Akash Dapke");
        res.compile().expect("Failed to compile Windows icon resource");
    }
}

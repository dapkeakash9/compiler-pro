fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "Compiler Pro");
        let desc = format!(
            "Compiler Pro v{} (CPUI Edition) - Portable C & C++ IDE by Akash Dapke",
            env!("CARGO_PKG_VERSION")
        );
        res.set("FileDescription", &desc);
        res.set("CompanyName", "Akash Dapke");
        res.set("LegalCopyright", "Made with love by Akash Dapke");
        res.compile().expect("Failed to compile Windows icon resource");
    }
}

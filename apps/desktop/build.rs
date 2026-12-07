fn main() {
    println!("cargo:rerun-if-changed=assets/conite.ico");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/conite.ico");
        resource.set("ProductName", "Conite");
        resource.set("FileDescription", "Conite local development environment");
        resource.set("OriginalFilename", "conite.exe");
        resource.set("LegalCopyright", "MIT");
        resource
            .compile()
            .expect("compile Conite's Windows icon and version resource");
    }
}

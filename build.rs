fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/opendownloader.ico");
        res.set("ProductName", "OpenDownloader");
        res.set("CompanyName", "openslops");
        res.set("LegalCopyright", "Copyright (c) 2026 openslops.com");
        res.set("FileDescription", "OpenDownloader — Fast, robust, multithreaded download manager");
        if let Err(err) = res.compile() {
            panic!("failed to compile Windows resources: {err}");
        }
    }
}

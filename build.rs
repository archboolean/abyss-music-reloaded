fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        if std::path::Path::new("assets/icons/icon.ico").exists() {
            res.set_icon("assets/icons/icon.ico");
        }
        res.set("ProductName", "AbyssMusic Reloaded");
        res.set("FileDescription", "AbyssMusic Reloaded — Native Rust Music Player");
        res.set("FileVersion", "2.2.0.0");
        res.set("ProductVersion", "2.2.0.0");
        let _ = res.compile();
    }
}

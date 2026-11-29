fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon_path = "../../assets/icon.ico";
        if std::path::Path::new(icon_path).exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon(icon_path);
            if let Err(err) = res.compile() {
                panic!("Failed to compile Windows icon resource: {err}");
            }
        } else {
            println!(
                "cargo:warning=Icon file not found at {icon_path}, skipping resource embedding"
            );
        }
    }
}

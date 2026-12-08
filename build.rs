fn main() {
    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/app.ico");
        println!("cargo:rerun-if-changed=windows/app.manifest");

        let mut res = winresource::WindowsResource::new();
        res.set_icon("windows/app.ico");
        res.set_manifest_file("windows/app.manifest");
        res.set("ProductName", "达里奥提肛小助手");
        res.set(
            "FileDescription",
            "达里奥提肛小助手 — AI 运行联动托盘提肛节拍器",
        );
        res.set("OriginalFilename", "dario-tigang.exe");
        res.compile().expect("failed to compile Windows resources");
    }
}

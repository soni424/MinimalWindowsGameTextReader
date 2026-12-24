use std::process::Command;

fn main() {
    // The release script passes a fixed stamp. Other builds only name the source revision.
    let git = |args: &[&str]| Command::new("git").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let build = std::env::var("GTR_BUILD").unwrap_or_else(|_| format!("development build {}", git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default()));
    println!("cargo:rustc-env=GTR_BUILD={build}");
    for file in ["assets/app.manifest", "assets/app_icon.ico", "build.rs"] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-env-changed=GTR_BUILD");

    let mut resources = winresource::WindowsResource::new();
    resources
        .set_icon("assets/app_icon.ico")
        .set_manifest_file("assets/app.manifest")
        .set("ProductName", "Game Text Reader")
        .set("FileDescription", "Game Text Reader")
        .set("OriginalFilename", "GameTextReader.exe")
        .set("LegalCopyright", "MIT License")
        .set("Comments", &build);
    resources.compile().expect("the Windows SDK compiles the icon and version details");
}

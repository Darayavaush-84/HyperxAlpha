fn main() {
    #[cfg(feature = "desktop")]
    {
        println!("cargo:rerun-if-changed=ui");
        println!("cargo:rerun-if-changed=assets/icon.png");
        tauri_build::build();
    }
}

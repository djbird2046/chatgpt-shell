fn main() {
    println!("cargo:rerun-if-changed=vitul.conf.json");
    std::fs::copy("vitul.conf.json", "tauri.conf.json")
        .expect("failed to prepare the Vitul runtime config");
    vitul_build::build();
}

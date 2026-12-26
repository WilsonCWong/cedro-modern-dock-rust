fn main() {
    // Rebuild the embedded frontend when UI files change.
    println!("cargo:rerun-if-changed=../ui");
    println!("cargo:rerun-if-changed=../ui/index.html");
    println!("cargo:rerun-if-changed=../ui/app.js");
    println!("cargo:rerun-if-changed=../ui/styles.css");
    tauri_build::build()
}

fn main() {
    // See `NvOptimusEnablement` in src/main.rs.
    println!("cargo:rustc-link-arg-bins=/EXPORT:NvOptimusEnablement,DATA");
    tauri_build::build();
}

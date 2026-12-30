fn main() {
    // Ver `NvOptimusEnablement` em src/main.rs.
    println!("cargo:rustc-link-arg-bins=/EXPORT:NvOptimusEnablement,DATA");
    println!("cargo:rerun-if-changed=build.rs");
}

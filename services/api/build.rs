fn main() {
    // Without this, a new migration alone does not trigger a rebuild.
    println!("cargo:rerun-if-changed=migrations");
}

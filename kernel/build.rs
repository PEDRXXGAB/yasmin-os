fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg=-T{dir}/linker-x86_64.ld");
    println!("cargo:rerun-if-changed=linker-x86_64.ld");
}

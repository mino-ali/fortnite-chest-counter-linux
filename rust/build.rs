fn main() {
    println!("cargo:rustc-link-lib=gtk-layer-shell");
    println!("cargo:rustc-link-lib=ayatana-appindicator3");
}

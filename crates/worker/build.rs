fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // le librerie di Windows si cercano solo nella sua cartella: una DLL lasciata accanto al programma non viene caricata
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}

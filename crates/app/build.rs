fn main() {
    // le librerie di Windows si cercano solo nella sua cartella: una DLL lasciata accanto al programma non viene caricata
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rerun-if-changed=assets");
    embed_resource::compile("assets/turbopdf.rc", embed_resource::NONE).manifest_optional().unwrap();
}

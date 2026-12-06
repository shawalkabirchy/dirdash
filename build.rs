// Embeds dirdash.rc: version information and the application manifest.
fn main() {
    println!("cargo:rerun-if-changed=dirdash.rc");
    println!("cargo:rerun-if-changed=dirdash.exe.manifest");
    embed_resource::compile("dirdash.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
}

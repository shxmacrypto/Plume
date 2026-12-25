// Windows resources of plume-replay.exe: icon, version information, manifest (shared with the browser).
include!("../../tools/icon_res.rs");
fn main() {
    embed_icon(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand/plume-replay.ico"), "Plume Replay", "plume-replay.exe");
}

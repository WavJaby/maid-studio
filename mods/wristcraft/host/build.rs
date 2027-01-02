// the shared sources keep the watch's side of the codec under the gates' cfg: on here, for the tests
fn main() {
    println!("cargo::rustc-check-cfg=cfg(watch_probe)");
    println!("cargo::rustc-cfg=watch_probe");
}

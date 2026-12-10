use cef::build_util::mac::{bundle, BundleInfo};
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let target = PathBuf::from(args.next().expect("usage: bundle <target/profile dir> <out dir>"));
    let out = PathBuf::from(args.next().expect("usage: bundle <target/profile dir> <out dir>"));
    let info = BundleInfo::new(
        "spike",
        "dev.inertial.spike",
        "Inertial Spike",
        "English",
        semver::Version::new(0, 0, 1),
    );
    let app = bundle(&out, &target, "spike", "spike_helper", None, info).unwrap();
    println!("{}", app.display());
}

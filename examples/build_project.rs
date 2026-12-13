//! Compile a declarative project into a DWIN_SET folder.
//!
//!     cargo run --example build_project -- demo/project.yaml out/

use dwin::adv;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: build_project PROJECT.yaml [OUTDIR]");
        std::process::exit(2);
    }
    let project = adv::Project::load(Path::new(&args[1])).expect("project");
    let out = args.get(2).map(|s| s.as_str()).unwrap_or("out");
    let written = adv::write_dwin_set(&project, &Path::new(out).join("DWIN_SET")).expect("build");
    for path in written {
        println!("{}", path);
    }
}

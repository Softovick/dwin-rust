//! Declarative project compiler: YAML -> 13.bin / 14.bin / 22.bin / *.icl / T5LCFG.CFG.
//!
//! The generated files are byte-identical to the Python and Go implementations for the
//! same project (image libraries differ only in JPEG encoder output).

pub mod build;
pub mod cfg;
pub mod charts;
pub mod disk;
pub mod display;
pub mod fonts;
mod gb2312;
pub mod icl;
pub mod image;
pub mod preview;
pub mod project;
pub mod record;
pub mod spec;
pub mod touch;

pub use build::{
    build_all, build_all_with_split, build_notice_14, upload, write_dwin_set, Backgrounds,
    ProjectFiles,
};
pub use project::{Project, ProjectError};

//! Core types for Explainer Studio packages: manifest, timeline, lexicon, locations,
//! library folders, review notes and progress signals.

pub mod claude;
pub mod lexicon;
pub mod library;
pub mod manifest;
pub mod notes;
pub mod package;
pub mod progress;
pub mod pronounce;
pub mod template;
pub mod timeline;
pub mod util;

pub use lexicon::Lexicon;
pub use manifest::*;
pub use package::*;
pub use timeline::*;

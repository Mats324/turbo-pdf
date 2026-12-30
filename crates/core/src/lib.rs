//! Tipi condivisi di turboPDF: geometria, testo di pagina, avanzamento, impostazioni.
//! Qui non entrano né GPUI né API di Windows.
pub mod adapt;
pub mod board;
pub mod csv;
pub mod diff;
pub mod dock;
pub mod geom;
pub mod job;
pub mod page;
pub mod range;
pub mod session;
pub mod settings;
pub mod store;
pub mod text;

pub use geom::{PageGeom, Rect};
pub use job::Job;
pub use page::*;
pub use text::{Char, FindOptions, PageText};

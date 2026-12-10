mod copy;
mod delete;
pub mod merge;

pub use copy::{Duplicate, ExtractPoint};
pub use delete::{Delete, Purge};
pub use merge::MergeInto;

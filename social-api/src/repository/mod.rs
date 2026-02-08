//! Repository module - Database access layer

mod like_repository;
mod postgres;

pub use like_repository::*;
pub use postgres::*;

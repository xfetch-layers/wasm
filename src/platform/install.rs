#[cfg(not(windows))]
pub(crate) use super::shared::install::name_from_path;
#[cfg(windows)]
pub(crate) use super::windows::install::name_from_path;

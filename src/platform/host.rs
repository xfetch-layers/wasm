#[cfg(not(windows))]
pub(crate) use super::shared::host::seed_env;
#[cfg(windows)]
pub(crate) use super::windows::host::seed_env;

#[cfg(not(windows))]
pub(crate) use super::shared::fs::{
    clear_staged_readonly, prepare_mount_host, replace_file, restore_readonly, source_readonly,
    sync_temp,
};
#[cfg(windows)]
pub(crate) use super::windows::fs::{
    clear_staged_readonly, prepare_mount_host, replace_file, restore_readonly, source_readonly,
    sync_temp,
};

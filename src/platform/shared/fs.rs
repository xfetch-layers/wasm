use crate::policy::FsMount;
use std::fs;
use std::io;
use std::path::Path;

pub(crate) fn source_readonly(_source: &Path) -> bool {
    false
}

pub(crate) fn clear_staged_readonly(_temp: &Path, _readonly: bool) {}

pub(crate) fn restore_readonly(_dest: &Path, _readonly: bool) {}

pub(crate) fn sync_temp(path: &Path) -> io::Result<()> {
    fs::File::open(path)?.sync_all()
}

pub(crate) fn replace_file(temp: &Path, dest: &Path) -> io::Result<()> {
    fs::rename(temp, dest)
}

pub(crate) fn prepare_mount_host(_mount: &FsMount) {}

use crate::manifest::FsMode;
use crate::policy::FsMount;
use std::fs;
use std::io;
use std::path::Path;

pub(crate) fn source_readonly(source: &Path) -> bool {
    fs::metadata(source)
        .map(|meta| meta.permissions().readonly())
        .unwrap_or(false)
}

pub(crate) fn clear_staged_readonly(temp: &Path, readonly: bool) {
    if readonly {
        set_readonly(temp, false);
    }
}

pub(crate) fn restore_readonly(dest: &Path, readonly: bool) {
    if readonly {
        set_readonly(dest, true);
    }
}

pub(crate) fn sync_temp(path: &Path) -> io::Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

pub(crate) fn replace_file(temp: &Path, dest: &Path) -> io::Result<()> {
    if dest.exists() {
        set_readonly(dest, false);
    }
    let mut last_error = None;
    for attempt in 0..5u64 {
        match fs::rename(temp, dest) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied && attempt < 4 => {
                last_error = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_error.unwrap_or_else(|| io::Error::other("failed to replace file")))
}

pub(crate) fn prepare_mount_host(mount: &FsMount) {
    if mount.mode == FsMode::Rw {
        let _ = fs::create_dir_all(&mount.host);
    }
}

fn set_readonly(path: &Path, readonly: bool) {
    if let Ok(meta) = fs::metadata(path) {
        let mut permissions = meta.permissions();
        if permissions.readonly() != readonly {
            permissions.set_readonly(readonly);
            let _ = fs::set_permissions(path, permissions);
        }
    }
}

//! Verify and remove private trees relative to retained directory descriptors.
use crate::{Error, Result};

pub(super) struct TreeEntry {
    name: std::ffi::CString,
    identity: (u64, u64),
    directory: Option<std::fs::File>,
    children: Vec<TreeEntry>,
}
impl TreeEntry {
    pub(super) fn keep_directory(&self) -> Result<File> {
        Ok(self
            .directory
            .as_ref()
            .ok_or(Error::Invalid("unsafe_owned_tree"))?
            .try_clone()?)
    }
}
use std::fs::File;

#[allow(clippy::unnecessary_cast)] // dev_t/ino_t differ between Linux and macOS.
pub(super) fn inode(stat: &libc::stat) -> (u64, u64) {
    (stat.st_dev as u64, stat.st_ino as u64)
}
pub(super) fn fd_stat(file: &std::fs::File) -> Result<libc::stat> {
    use std::os::fd::AsRawFd;
    let mut stat = std::mem::MaybeUninit::uninit();
    if unsafe { libc::fstat(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { stat.assume_init() })
}
pub(super) fn entry_stat(parent: &std::fs::File, name: &std::ffi::CStr) -> Result<libc::stat> {
    use std::os::fd::AsRawFd;
    let mut stat = std::mem::MaybeUninit::uninit();
    if unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { stat.assume_init() })
}
pub(super) fn safe_entry(stat: &libc::stat, directory: bool) -> Result<()> {
    if stat.st_uid != unsafe { libc::geteuid() }
        || stat.st_mode & libc::S_IFMT
            != if directory {
                libc::S_IFDIR
            } else {
                libc::S_IFREG
            }
        || stat.st_mode & 0o7777 != if directory { 0o700 } else { 0o600 }
        || (!directory && stat.st_nlink != 1)
    {
        return Err(Error::Invalid("unsafe_owned_tree"));
    }
    Ok(())
}
pub(super) fn open_directory(
    parent: &std::fs::File,
    name: &std::ffi::CStr,
) -> Result<std::fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    safe_entry(&fd_stat(&file)?, true)?;
    Ok(file)
}
#[cfg(target_os = "linux")]
unsafe fn errno_pointer() -> *mut libc::c_int {
    unsafe { libc::__errno_location() }
}
#[cfg(target_os = "macos")]
unsafe fn errno_pointer() -> *mut libc::c_int {
    unsafe { libc::__error() }
}
struct DirectoryStream(*mut libc::DIR);
impl Drop for DirectoryStream {
    fn drop(&mut self) {
        unsafe { libc::closedir(self.0) };
    }
}
pub(super) fn entry_names(directory: &std::fs::File) -> Result<Vec<std::ffi::CString>> {
    use std::os::fd::AsRawFd;
    // A fresh open-file description avoids sharing directory offsets between
    // proof scans. fdopendir owns only this new descriptor.
    let descriptor = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            c".".as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if descriptor < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let stream = unsafe { libc::fdopendir(descriptor) };
    if stream.is_null() {
        unsafe { libc::close(descriptor) };
        return Err(std::io::Error::last_os_error().into());
    }
    let stream = DirectoryStream(stream);
    let mut names = Vec::new();
    loop {
        unsafe {
            *errno_pointer() = 0;
        }
        let entry = unsafe { libc::readdir(stream.0) };
        if entry.is_null() {
            if unsafe { *errno_pointer() } != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            break;
        }
        let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) };
        if name == c"." || name == c".." {
            continue;
        }
        if names.len() >= 4096 {
            return Err(Error::Invalid("owned_tree_bound"));
        }
        names.push(name.to_owned());
    }
    names.sort();
    Ok(names)
}
pub(super) fn snapshot_tree(
    directory: &std::fs::File,
    depth: usize,
    count: &mut usize,
) -> Result<Vec<TreeEntry>> {
    if depth > 8 {
        return Err(Error::Invalid("owned_tree_bound"));
    }
    let names = entry_names(directory)?;
    if depth >= 8 && !names.is_empty() {
        return Err(Error::Invalid("owned_tree_bound"));
    }
    let device = inode(&fd_stat(directory)?).0;
    names
        .into_iter()
        .map(|name| snapshot_entry(directory, name, depth, count, device))
        .collect()
}
pub(super) fn snapshot_entry(
    directory: &std::fs::File,
    name: std::ffi::CString,
    depth: usize,
    count: &mut usize,
    device: u64,
) -> Result<TreeEntry> {
    *count += 1;
    if *count > 4096 {
        return Err(Error::Invalid("owned_tree_bound"));
    }
    let stat = entry_stat(directory, &name)?;
    let identity = inode(&stat);
    let is_directory = stat.st_mode & libc::S_IFMT == libc::S_IFDIR;
    safe_entry(&stat, is_directory)?;
    if identity.0 != device {
        return Err(Error::Invalid("unsafe_owned_tree"));
    }
    let (child, children) = if is_directory {
        let child = open_directory(directory, &name)?;
        if inode(&fd_stat(&child)?) != identity {
            return Err(Error::Invalid("owned_tree_changed"));
        }
        let children = snapshot_tree(&child, depth + 1, count)?;
        (Some(child), children)
    } else {
        (None, Vec::new())
    };
    Ok(TreeEntry {
        name,
        identity,
        directory: child,
        children,
    })
}
pub(super) fn unlink_tree(parent: &std::fs::File, entries: Vec<TreeEntry>) -> Result<()> {
    use std::os::fd::AsRawFd;
    for entry in entries {
        let stat = entry_stat(parent, &entry.name)?;
        safe_entry(&stat, entry.directory.is_some())?;
        if inode(&stat) != entry.identity {
            return Err(Error::Invalid("owned_tree_changed"));
        }
        let flags = if let Some(directory) = entry.directory {
            if inode(&fd_stat(&directory)?) != entry.identity {
                return Err(Error::Invalid("owned_tree_changed"));
            }
            unlink_tree(&directory, entry.children)?;
            if inode(&entry_stat(parent, &entry.name)?) != entry.identity {
                return Err(Error::Invalid("owned_tree_changed"));
            }
            libc::AT_REMOVEDIR
        } else {
            0
        };
        if unsafe { libc::unlinkat(parent.as_raw_fd(), entry.name.as_ptr(), flags) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

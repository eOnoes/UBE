//! Scoped filesystem operations for the save transaction protocol.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
/// A single protocol-generated filename, never an arbitrary relative path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaveFile(pub(crate) String);
impl SaveFile {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
/// All data IO and publication operations are replaceable for fault testing.
pub trait SaveFs: Send + Sync {
    type File: Read + Write + Send;
    type Lock: Send;
    fn lock(&self, file: &SaveFile, shared: bool) -> io::Result<Self::Lock>;
    fn open_read(&self, file: &SaveFile, limit: usize) -> io::Result<Option<Self::File>>;
    fn create_new(&self, file: &SaveFile) -> io::Result<Self::File>;
    fn sync(&self, file: &Self::File) -> io::Result<()>;
    fn close(&self, file: Self::File) -> io::Result<()>;
    fn replace(&self, from: &SaveFile, to: &SaveFile) -> io::Result<()>;
    fn remove(&self, file: &SaveFile) -> io::Result<()>;
}
/// Existing explicit directory only. User-data discovery/creation is separate.
/// Refuses symlinks/reparse points in the root ancestry and leaf paths. This is
/// not an isolation boundary against a hostile process concurrently swapping directories.
#[derive(Clone, Debug)]
pub struct NativeSaveFs {
    root: PathBuf,
}
impl NativeSaveFs {
    pub fn new(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref();
        if !root.is_absolute() {
            return Err(io::Error::other("save root must be absolute"));
        }
        check_root(root)?;
        let root = root.canonicalize()?;
        check_root(&root)?;
        Ok(Self { root })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    fn path(&self, file: &SaveFile) -> io::Result<PathBuf> {
        check_root(&self.root)?;
        if file.0.is_empty()
            || file.0.len() > 192
            || !file
                .0
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || file.0 == "."
            || file.0 == ".."
        {
            return Err(io::Error::other("invalid save protocol filename"));
        }
        let path = self.root.join(&file.0);
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                if !meta.is_file() || linked(&meta) {
                    return Err(io::Error::other(
                        "save leaf is not a regular non-reparse file",
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(path)
    }
}
fn linked(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}
fn check_root(root: &Path) -> io::Result<()> {
    for ancestor in root.ancestors() {
        let meta = fs::symlink_metadata(ancestor)?;
        if !meta.is_dir() || linked(&meta) {
            return Err(io::Error::other(
                "save root ancestry contains a non-directory or reparse point",
            ));
        }
    }
    Ok(())
}
impl SaveFs for NativeSaveFs {
    type File = File;
    type Lock = File;
    fn lock(&self, name: &SaveFile, shared: bool) -> io::Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path(name)?)?;
        if shared {
            file.try_lock_shared()?;
        } else {
            file.try_lock()?;
        }
        Ok(file)
    }
    fn open_read(&self, name: &SaveFile, limit: usize) -> io::Result<Option<File>> {
        match File::open(self.path(name)?) {
            Ok(file) => {
                let meta = file.metadata()?;
                if !meta.is_file() || linked(&meta) || meta.len() > limit as u64 {
                    return Err(io::Error::other(
                        "save file is unsafe or exceeds byte limit",
                    ));
                }
                Ok(Some(file))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn create_new(&self, name: &SaveFile) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(self.path(name)?)
    }
    fn sync(&self, file: &File) -> io::Result<()> {
        file.sync_all()
    }
    fn close(&self, file: File) -> io::Result<()> {
        drop(file);
        Ok(())
    }
    fn replace(&self, from: &SaveFile, to: &SaveFile) -> io::Result<()> {
        fs::rename(self.path(from)?, self.path(to)?)
    }
    fn remove(&self, file: &SaveFile) -> io::Result<()> {
        fs::remove_file(self.path(file)?)
    }
}

//! Reads the files of a game, which are either in a folder or together in one file.
//!
//! The editor works with folders. A game that was built has a pack, see [`write_pack`]. After
//! [`mount`], everything that reads files with the functions here finds them in the pack, as if
//! it were a folder. Files in packs cannot be changed.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
    time::SystemTime,
};

/// The file starts with this, then the length of the list of files, then this list.
const MAGIC: [u8; 8] = *b"REPACK01";
const HEADER_SIZE: u64 = 16;

static PACKS: RwLock<Vec<Arc<Pack>>> = RwLock::new(Vec::new());

#[derive(Debug)]
struct Pack {
    file: PathBuf,
    /// The folder that it takes the place of.
    root: PathBuf,
    /// Where the first file starts.
    start: u64,
    /// Offset after `start` and length, by the path with `/` in it.
    entries: BTreeMap<String, (u64, u64)>,
}

impl Pack {
    fn read_list(file: &Path, root: &Path) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "it is not a pack");
        let mut reader = File::open(file)?;
        let size = reader.metadata()?.len();
        let mut header = [0; HEADER_SIZE as usize];
        reader.read_exact(&mut header)?;
        let (magic, length) = header.split_at(MAGIC.len());
        let length = u64::from_le_bytes(length.try_into().map_err(|_| invalid())?);
        let start = HEADER_SIZE
            .checked_add(length)
            .filter(|start| *start <= size);
        let start = start.filter(|_| magic == MAGIC).ok_or_else(invalid)?;
        let mut list = Vec::new();
        reader.take(length).read_to_end(&mut list)?;
        let entries: BTreeMap<String, (u64, u64)> = serde_json::from_slice(&list)?;
        let is_inside = |(offset, length): &(u64, u64)| {
            let end = offset.checked_add(*length);
            end.is_some_and(|end| end <= size - start)
        };
        if !entries.values().all(is_inside) {
            return Err(invalid());
        }
        Ok(Self {
            file: file.to_owned(),
            root: root.to_owned(),
            start,
            entries,
        })
    }

    fn open(&self, name: &str) -> io::Result<StoredFile> {
        let (offset, length) = *self.entries.get(name).ok_or(io::ErrorKind::NotFound)?;
        // Opened every time, because several threads read at once.
        let mut file = File::open(&self.file)?;
        let start = self.start + offset;
        file.seek(SeekFrom::Start(start))?;
        Ok(StoredFile {
            file,
            start,
            length,
            position: 0,
        })
    }

    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let mut file = self.open(name)?;
        let length = file.length;
        let mut data = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
        file.read_to_end(&mut data)?;
        if data.len() as u64 == length {
            Ok(data)
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }
}

/// A file in a folder or a pack.
#[derive(Debug)]
pub struct StoredFile {
    file: File,
    /// Where it starts in the pack.
    start: u64,
    length: u64,
    position: u64,
}

impl Read for StoredFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let rest = self.length.saturating_sub(self.position);
        let count = (&mut self.file).take(rest).read(buffer)?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for StoredFile {
    fn seek(&mut self, place: SeekFrom) -> io::Result<u64> {
        let position = match place {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.length.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        self.file
            .seek(SeekFrom::Start(self.start + self.position))?;
        Ok(self.position)
    }
}

/// Lets a pack take the place of a folder, which does not have to exist.
pub fn mount(file: &Path, root: &Path) -> io::Result<()> {
    let pack = Pack::read_list(file, root)?;
    let mut packs = PACKS.write().unwrap_or_else(PoisonError::into_inner);
    packs.retain(|other| other.root != root);
    packs.push(Arc::new(pack));
    Ok(())
}

/// The pack with a path, and its name in there.
fn find(path: &Path) -> Option<(Arc<Pack>, String)> {
    let packs = PACKS.read().unwrap_or_else(PoisonError::into_inner);
    packs.iter().find_map(|pack| {
        let path = path.strip_prefix(&pack.root).ok()?;
        Some((pack.clone(), pack_name(path)))
    })
}

/// The same on all systems, and without `.` and `..`.
fn pack_name(path: &Path) -> String {
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(part) => parts.push(part.to_string_lossy()),
            _ => {}
        }
    }
    parts.join("/")
}

/// Whether a path is in a pack.
pub fn is_packed(path: &Path) -> bool {
    find(path).is_some()
}

/// For reading only a part of a file.
pub fn open(path: &Path) -> io::Result<StoredFile> {
    if let Some((pack, name)) = find(path) {
        return pack.open(&name);
    }
    let file = File::open(path)?;
    Ok(StoredFile {
        length: file.metadata()?.len(),
        file,
        start: 0,
        position: 0,
    })
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match find(path) {
        Some((pack, name)) => pack.read(&name),
        None => fs::read(path),
    }
}

pub fn read_to_string(path: &Path) -> io::Result<String> {
    match find(path) {
        Some((pack, name)) => String::from_utf8(pack.read(&name)?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        None => fs::read_to_string(path),
    }
}

pub fn is_file(path: &Path) -> bool {
    match find(path) {
        Some((pack, name)) => pack.entries.contains_key(&name),
        None => path.is_file(),
    }
}

/// When a file was changed. `None` in packs.
pub fn modified(path: &Path) -> Option<SystemTime> {
    if is_packed(path) {
        return None;
    }
    fs::metadata(path).ok()?.modified().ok()
}

/// All files in a folder and the folders in it, without hidden ones. What cannot be read is
/// left out.
pub fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    match find(folder) {
        Some((pack, name)) => {
            let prefix = if name.is_empty() { name } else { name + "/" };
            let names = pack.entries.range(prefix.clone()..).map(|(name, _)| name);
            let names = names.take_while(|name| name.starts_with(&prefix));
            files.extend(names.map(|name| pack.root.join(name)));
        }
        None => collect_files(folder, &mut files),
    }
    files
}

fn collect_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        // Not through links, which could form a loop.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect_files(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// Puts files together in one. `files` contains their paths, and those in the pack.
pub fn write_pack(file: &Path, files: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    let with_path = |path: &Path, error: io::Error| {
        io::Error::new(error.kind(), format!("{}: {error}", path.display()))
    };
    let mut entries = BTreeMap::new();
    let mut offset = 0;
    for (source, name) in files {
        let length = fs::metadata(source).map_err(|error| with_path(source, error))?;
        let length = length.len();
        entries.insert(pack_name(name), (offset, length));
        offset += length;
    }
    let list = serde_json::to_vec(&entries)?;
    let mut writer = BufWriter::new(File::create(file).map_err(|error| with_path(file, error))?);
    writer.write_all(&MAGIC)?;
    writer.write_all(&(list.len() as u64).to_le_bytes())?;
    writer.write_all(&list)?;
    for (source, name) in files {
        let mut reader = File::open(source).map_err(|error| with_path(source, error))?;
        let length = io::copy(&mut reader, &mut writer)?;
        if entries
            .get(&pack_name(name))
            .is_none_or(|entry| entry.1 != length)
        {
            let error = io::Error::other("it was changed while the game was built");
            return Err(with_path(source, error));
        }
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    #[test]
    fn packs_take_the_place_of_folders() {
        let folder = TestFolder::new();
        let root = folder.0.join("Game");
        fs::create_dir_all(root.join("Assets/Sub")).unwrap();
        for (name, text) in [
            ("Assets/a.txt", "first"),
            ("Assets/Sub/ż.txt", ""),
            ("b", "last"),
        ] {
            fs::write(root.join(name), text).unwrap();
        }
        let mut files = files_in(&root);
        files.sort();
        assert_eq!(files.len(), 3);
        let names = files.iter().map(|file| {
            let name = file.strip_prefix(&root).unwrap().to_owned();
            (file.clone(), name)
        });
        let names: Vec<_> = names.collect();
        let pack = folder.0.join("game.pack");
        write_pack(&pack, &names).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(!is_file(&root.join("b")));

        mount(&pack, &root).unwrap();
        assert_eq!(
            read_to_string(&root.join("Assets/Sub/../a.txt")).unwrap(),
            "first"
        );
        assert_eq!(read(&root.join("b")).unwrap(), b"last");
        let mut file = open(&root.join("Assets/a.txt")).unwrap();
        file.seek(SeekFrom::End(-2)).unwrap();
        let mut end = String::new();
        file.read_to_string(&mut end).unwrap();
        assert_eq!(end, "st");
        assert!(is_file(&root.join("Assets/Sub/ż.txt")) && !is_file(&root.join("Assets")));
        assert_eq!(files_in(&root.join("Assets")).len(), 2);
        let missing = read(&root.join("c")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn damaged_packs_are_rejected() {
        let folder = TestFolder::new();
        let (source, pack) = (folder.0.join("a"), folder.0.join("game.pack"));
        fs::write(&source, "contents").unwrap();
        write_pack(&pack, &[(source, "a".into())]).unwrap();
        let data = fs::read(&pack).unwrap();
        for damaged in [
            &data[..data.len() - 1],
            &data[..12],
            b"no pack at all, just text",
        ] {
            fs::write(&pack, damaged).unwrap();
            assert!(mount(&pack, &folder.0.join("Game")).is_err());
        }
    }
}

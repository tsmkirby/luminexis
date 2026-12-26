use super::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    io::{Read, Write},
    sync::atomic::{AtomicBool, Ordering},
};

mod naming;
pub use naming::ImportNaming;

#[derive(Clone, Debug)]
pub struct ImportSource {
    pub path: PathBuf,
    /// Set for mounted cards/cameras. Only DCIM is scanned, and the volume
    /// itself is protected from use as a destination.
    pub card: bool,
}

#[derive(Clone, Debug)]
pub struct ImportFile {
    pub path: PathBuf,
    pub root: PathBuf,
    pub protected_volume: Option<PathBuf>,
    pub size: i64,
    pub mtime_ns: i64,
    pub metadata: PhotoMetadata,
    pub imported: bool,
}

impl ImportFile {
    fn capture_wall(&self) -> Option<i64> {
        self.metadata.capture_us.and_then(|us| {
            us.checked_add(i64::from(self.metadata.offset_minutes.unwrap_or(0)) * 60_000_000)
        })
    }
}

#[derive(Clone, Debug)]
pub struct ImportItem {
    pub members: Vec<ImportFile>,
}

impl ImportItem {
    pub fn preview(&self, jpeg: bool) -> &ImportFile {
        if self.members.len() == 2 && jpeg {
            &self.members[1]
        } else {
            &self.members[0]
        }
    }

    pub fn already_imported(&self) -> bool {
        self.members.iter().all(|file| file.imported)
    }
}

#[derive(Default, Debug)]
pub struct ImportPreview {
    pub items: Vec<ImportItem>,
    pub issues: Vec<String>,
    pub cancelled: bool,
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn dcim(root: &Path) -> Option<PathBuf> {
    fs::read_dir(root)
        .ok()?
        .filter_map(|entry| entry.ok())
        .find_map(|entry| {
            (entry.file_name().eq_ignore_ascii_case("DCIM") && entry.file_type().ok()?.is_dir())
                .then(|| entry.path())
        })
}

/// Mounted card readers and cameras that expose their media as a drive.
#[cfg(windows)]
pub fn mounted_import_sources() -> Vec<ImportSource> {
    use windows::Win32::{
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    };
    use windows::core::PCWSTR;
    // SAFETY: this call takes no pointers. The root strings below are terminated.
    let drives = unsafe { GetLogicalDrives() };
    (0..26)
        .filter_map(|n| {
            if drives & (1 << n) == 0 {
                return None;
            }
            let root = [u16::from(b'A' + n), b':' as u16, b'\\' as u16, 0];
            let kind = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
            if !matches!(kind, DRIVE_REMOVABLE | DRIVE_FIXED) {
                return None;
            }
            let path = PathBuf::from(String::from_utf16_lossy(&root[..3]));
            let card = dcim(&path).is_some();
            (card || kind == DRIVE_REMOVABLE).then_some(ImportSource { path, card })
        })
        .collect()
}

#[cfg(not(windows))]
pub fn mounted_import_sources() -> Vec<ImportSource> {
    Vec::new()
}

fn group_files(files: Vec<ImportFile>) -> Vec<ImportItem> {
    type PairKey = (PathBuf, String, i64);
    let mut groups: BTreeMap<PairKey, (Vec<ImportFile>, Vec<ImportFile>)> = BTreeMap::new();
    let mut items = Vec::new();
    for file in files {
        let ext = extension(&file.path);
        if let Some(time) = file
            .capture_wall()
            .filter(|_| !matches!(ext.as_str(), "tif" | "tiff"))
        {
            let key = (
                file.path.parent().unwrap().into(),
                file.path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
                time,
            );
            let (raw, jpeg) = groups.entry(key).or_default();
            if matches!(ext.as_str(), "jpg" | "jpeg") {
                jpeg.push(file);
            } else {
                raw.push(file);
            }
        } else {
            items.push(ImportItem {
                members: vec![file],
            });
        }
    }
    for (_, (raw, jpeg)) in groups {
        let mut jpeg = jpeg.into_iter();
        for file in raw {
            let mut members = vec![file];
            members.extend(jpeg.next());
            items.push(ImportItem { members });
        }
        items.extend(jpeg.map(|file| ImportItem {
            members: vec![file],
        }));
    }
    items
}

fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

impl Catalogue {
    /// Inspect only. Hash catalogue candidates after the cheap path/size/mtime check.
    pub fn preview_import(
        &self,
        sources: &[ImportSource],
        recursive: bool,
        reader: &impl MetadataReader,
        cancel: &AtomicBool,
        mut progress: impl FnMut(usize),
    ) -> Result<ImportPreview> {
        let mut found = BTreeMap::new();
        let mut preview = ImportPreview::default();
        let volumes: Vec<_> = mounted_import_sources()
            .into_iter()
            .filter_map(|source| fs::canonicalize(source.path).ok())
            .collect();
        for source in sources {
            if cancelled(cancel) {
                break;
            }
            let entries = (|| {
                let path = fs::canonicalize(&source.path)?;
                let root = if path.is_file() {
                    path.parent().unwrap()
                } else {
                    &path
                };
                let protected = if source.card {
                    Some(path.clone())
                } else {
                    volumes
                        .iter()
                        .find(|volume| path.starts_with(volume))
                        .cloned()
                };
                let scan = if source.card {
                    dcim(&path).ok_or("Missing DCIM folder")?
                } else {
                    path.clone()
                };
                let depth = if recursive || source.card {
                    usize::MAX
                } else {
                    1
                };
                for entry in walkdir::WalkDir::new(scan)
                    .max_depth(depth)
                    .follow_links(false)
                    .into_iter()
                    .filter_entry(|entry| !entry.path().starts_with(&self.store))
                {
                    if cancelled(cancel) {
                        break;
                    }
                    match entry {
                        Ok(entry) if entry.file_type().is_file() && supported(entry.path()) => {
                            let existing = found
                                .entry(entry.into_path())
                                .or_insert_with(|| (root.to_owned(), None));
                            if protected.is_some() {
                                *existing = (root.to_owned(), protected.clone());
                            }
                        }
                        Ok(_) => {}
                        Err(error) => preview.issues.push(error.to_string()),
                    }
                }
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
            })();
            if let Err(error) = entries {
                preview
                    .issues
                    .push(format!("{}: {error}", source.path.display()));
            }
        }
        let mut lookup = self.db.prepare(
            "SELECT hash, camera, capture_us, offset_minutes, orientation FROM photos
             WHERE path=? AND size=? AND mtime_ns=? AND present=1",
        )?;
        struct Candidate {
            path: PathBuf,
            root: PathBuf,
            protected_volume: Option<PathBuf>,
            size: i64,
            mtime_ns: i64,
            old: Option<(Vec<u8>, PhotoMetadata)>,
        }
        let mut candidates = Vec::with_capacity(found.len());
        for (i, (path, (root, protected_volume))) in found.into_iter().enumerate() {
            if cancelled(cancel) {
                break;
            }
            if i % 32 == 0 {
                progress(i);
            }
            match (|| -> Result<Candidate> {
                let stat = fs::metadata(&path)?;
                let size = i64::try_from(stat.len())?;
                let mtime_ns = stamp(&stat)?;
                let old = lookup
                    .query_row(params![path_text(&path)?, size, mtime_ns], |r| {
                        Ok((
                            r.get::<_, Vec<u8>>(0)?,
                            PhotoMetadata {
                                camera: r.get(1)?,
                                capture_us: r.get(2)?,
                                offset_minutes: r.get(3)?,
                                orientation: r.get(4)?,
                                ..Default::default()
                            },
                        ))
                    })
                    .optional()?;
                Ok(Candidate {
                    path: path.clone(),
                    root,
                    protected_volume,
                    size,
                    mtime_ns,
                    old,
                })
            })() {
                Ok(candidate) => candidates.push(candidate),
                Err(error) if !cancelled(cancel) => preview
                    .issues
                    .push(format!("{}: {error}", path.display())),
                Err(_) => break,
            }
        }
        let budget = crate::parallel::ReadBudget::new();
        let mapped = crate::parallel::map(&candidates, Some(cancel), |candidate| {
            (|| -> Result<ImportFile> {
                let (metadata, imported) = match &candidate.old {
                    Some((hash, metadata))
                        if hash.as_slice()
                            == hash_cancellable(&candidate.path, cancel)?.as_bytes() =>
                    {
                        (metadata.clone(), true)
                    }
                    _ => {
                        // The reader loads the whole file.
                        let _claim = budget.claim(u64::try_from(candidate.size)?);
                        (reader.read(&candidate.path)?, false)
                    }
                };
                Ok(ImportFile {
                    path: candidate.path.clone(),
                    root: candidate.root.clone(),
                    protected_volume: candidate.protected_volume.clone(),
                    size: candidate.size,
                    mtime_ns: candidate.mtime_ns,
                    metadata,
                    imported,
                })
            })()
        });
        let mut files = Vec::with_capacity(mapped.len());
        for (candidate, result) in candidates.iter().zip(mapped) {
            match result {
                Some(Ok(file)) => files.push(file),
                Some(Err(error)) if !cancelled(cancel) => preview
                    .issues
                    .push(format!("{}: {error}", candidate.path.display())),
                None | Some(Err(_)) => break,
            }
        }
        progress(files.len());
        preview.cancelled = cancelled(cancel);
        if !preview.cancelled {
            preview.items = group_files(files);
        }
        Ok(preview)
    }
}

pub enum ImportMode {
    InPlace,
    Copy {
        destination: PathBuf,
        backup: Option<PathBuf>,
        naming: ImportNaming,
    },
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub imported: usize,
    pub duplicates: usize,
    pub cancelled: bool,
    pub issues: Vec<String>,
}

fn disk_full_or(error: io::Error, path: &Path) -> io::Error {
    if error.kind() == io::ErrorKind::StorageFull || matches!(error.raw_os_error(), Some(112 | 39)) {
        io::Error::new(
            io::ErrorKind::StorageFull,
            format!("The disk is full. Import could not copy {}.", path.display()),
        )
    } else {
        error
    }
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancelled(cancel) {
        Err(io::Error::other("Import cancelled"))
    } else {
        Ok(())
    }
}

pub(crate) fn stream(
    path: &Path,
    mut output: impl Write,
    check: impl Fn() -> io::Result<()>,
) -> io::Result<blake3::Hash> {
    let mut source = fs::File::open(path)?;
    let mut hash = blake3::Hasher::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        check()?;
        let n = source.read(&mut buffer)?;
        if n == 0 {
            return Ok(hash.finalize());
        }
        hash.update(&buffer[..n]);
        output.write_all(&buffer[..n]).map_err(|error| disk_full_or(error, path))?;
    }
}

fn hash_cancellable(path: &Path, cancel: &AtomicBool) -> io::Result<blake3::Hash> {
    stream(path, io::sink(), || check_cancel(cancel))
}

fn validate_stamp(file: &ImportFile) -> Result<fs::Metadata> {
    let stat = fs::metadata(&file.path)?;
    if i64::try_from(stat.len())? != file.size || stamp(&stat)? != file.mtime_ns {
        return Err("Source changed since preview. Refresh the source list.".into());
    }
    Ok(stat)
}

/// Create only descendants of the chosen existing directory. Refuse links
/// beneath it so a template cannot direct writes outside the chosen folder.
fn copy_folder(base: &Path, relative: &Path) -> Result<PathBuf> {
    let mut current = base.to_owned();
    for part in relative.components() {
        current.push(part);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let stat = fs::symlink_metadata(&current)?;
        let canonical = fs::canonicalize(&current)?;
        #[cfg(windows)]
        let redirected = {
            use std::os::windows::fs::MetadataExt;
            stat.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
        };
        #[cfg(not(windows))]
        let redirected = stat.file_type().is_symlink();
        if redirected || !canonical.starts_with(base) || !stat.is_dir() {
            return Err(
                format!("Destination subfolder is redirected: {}", current.display()).into(),
            );
        }
        current = canonical;
    }
    Ok(current)
}

struct PreparedCopy {
    path: PathBuf,
    temporary: Option<tempfile::NamedTempFile>,
}

/// Index sizes first. Hash comparable destination files only when a selected
/// source could match, then reuse results across the import.
#[derive(Default)]
struct DestinationFiles {
    by_size_and_type: HashMap<(u64, String), ContentCandidates>,
}

#[derive(Default)]
struct ContentCandidates {
    unread: Vec<PathBuf>,
    verified: HashMap<blake3::Hash, PathBuf>,
}

impl DestinationFiles {
    fn inspect(
        base: &Path,
        exclude: &HashSet<&Path>,
        sizes: &HashSet<u64>,
        cancel: &AtomicBool,
    ) -> Self {
        let mut index = Self::default();
        for entry in walkdir::WalkDir::new(base)
            .follow_links(false)
            .sort_by_file_name()
        {
            if cancelled(cancel) {
                break;
            }
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_file()
                || !supported(entry.path())
                || exclude.contains(entry.path())
            {
                continue;
            }
            if let Ok(stat) = entry.metadata() {
                if sizes.contains(&stat.len()) {
                    index
                        .by_size_and_type
                        .entry((stat.len(), extension(entry.path())))
                        .or_default()
                        .unread
                        .push(entry.into_path());
                }
            }
        }
        index
    }

    fn matching(
        &mut self,
        source: &ImportFile,
        expected: blake3::Hash,
        cancel: &AtomicBool,
    ) -> Option<PathBuf> {
        // Preserve type when cataloguing a preexisting duplicate.
        let candidates = self
            .by_size_and_type
            .get_mut(&(source.size as u64, extension(&source.path)))?;
        if let Some(path) = candidates.verified.get(&expected) {
            return Some(path.clone());
        }
        while !cancelled(cancel) {
            let path = candidates.unread.pop()?;
            if let Ok(hash) = hash_cancellable(&path, cancel) {
                candidates.verified.insert(hash, path.clone());
                if hash == expected {
                    return Some(path);
                }
            }
        }
        None
    }

    fn insert(&mut self, path: PathBuf, size: u64, hash: blake3::Hash) {
        self.by_size_and_type
            .entry((size, extension(&path)))
            .or_default()
            .verified
            .insert(hash, path);
    }
}

impl PreparedCopy {
    fn prepare(
        file: &ImportFile,
        base: &Path,
        relative: &Path,
        expected: blake3::Hash,
        cancel: &AtomicBool,
        index: &mut DestinationFiles,
        source_paths: &HashSet<&Path>,
    ) -> Result<Self> {
        if let Some(path) = index.matching(file, expected, cancel) {
            return Ok(Self {
                path,
                temporary: None,
            });
        }
        check_cancel(cancel)?;
        let name = relative.file_name().ok_or("Missing destination filename")?;
        let directory = copy_folder(base, relative.parent().unwrap_or(Path::new("")))?;
        let path = directory.join(name);
        if source_paths.contains(path.as_path())
            || path
                .to_string_lossy()
                .eq_ignore_ascii_case(&file.path.to_string_lossy())
        {
            return Err("The copy destination matches a source file".into());
        }
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if metadata.is_file()
                    && metadata.len() == file.size as u64
                    && hash_cancellable(&path, cancel)? == expected
                {
                    return Ok(Self {
                        path,
                        temporary: None,
                    });
                }
                return Err(
                    format!("A different file already exists at {}", path.display()).into(),
                );
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut temp = tempfile::NamedTempFile::new_in(&directory).map_err(|error| disk_full_or(error, directory.as_path()))?;
        let copied = stream(&file.path, temp.as_file_mut(), || check_cancel(cancel))?;
        if copied != expected || hash_cancellable(temp.path(), cancel)? != expected {
            return Err("Copy verification failed".into());
        }
        temp.as_file()
            .sync_all()
            .map_err(|error| disk_full_or(error, &path))?;
        Ok(Self {
            path,
            temporary: Some(temp),
        })
    }

    fn publish(self, hash: blake3::Hash, size: u64) -> Result<bool> {
        let Some(temp) = self.temporary else {
            let stat = fs::symlink_metadata(&self.path)?;
            if stat.is_file() && stat.len() == size && hash_file(&self.path)? == hash {
                return Ok(false);
            }
            return Err(
                format!("Destination changed during import: {}", self.path.display()).into(),
            );
        };
        match temp.persist_noclobber(&self.path) {
            Ok(_) => Ok(true),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                let stat = fs::symlink_metadata(&self.path)?;
                if stat.is_file() && stat.len() == size && hash_file(&self.path)? == hash {
                    Ok(false)
                } else {
                    Err(
                        format!("A different file already exists at {}", self.path.display())
                            .into(),
                    )
                }
            }
            Err(error) => Err(disk_full_or(error.error, &self.path).into()),
        }
    }
}

fn destination(path: &Path, store: &Path, sources: &HashSet<&Path>) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err("Choose a destination folder".into());
    }
    let base = fs::canonicalize(path)?;
    if !base.is_dir() || base.starts_with(store) || store.starts_with(&base) {
        return Err("Choose an existing folder separate from the catalogue store".into());
    }
    if sources.iter().any(|source| base.starts_with(source)) {
        return Err("Choose a destination outside the source card or camera".into());
    }
    Ok(base)
}

impl Catalogue {
    /// Import the picked items. Both members of a pair are imported; preview
    /// preference has no effect on the files or the generated sequence.
    pub fn commit_import(
        &mut self,
        items: &[ImportItem],
        mode: &ImportMode,
        reader: &impl MetadataReader,
        cancel: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<ImportReport> {
        self.require_writable()?;
        let files: Vec<_> = items
            .iter()
            .flat_map(|item| &item.members)
            .filter(|f| !f.imported)
            .collect();
        let source_paths: HashSet<_> = items
            .iter()
            .flat_map(|item| &item.members)
            .map(|file| file.path.as_path())
            .collect();
        let protected: HashSet<_> = items
            .iter()
            .flat_map(|item| &item.members)
            .filter_map(|file| file.protected_volume.as_deref())
            .collect();
        let copy = match mode {
            ImportMode::InPlace => None,
            ImportMode::Copy {
                destination: primary,
                backup,
                naming,
            } => {
                let primary = destination(primary, &self.store, &protected)?;
                let backup = backup
                    .as_ref()
                    .map(|b| destination(b, &self.store, &protected))
                    .transpose()?;
                if backup
                    .as_ref()
                    .is_some_and(|b| b.starts_with(&primary) || primary.starts_with(b))
                {
                    return Err("Destination and backup must be separate folders".into());
                }
                Some((primary, backup, naming))
            }
        };
        let total = files.len();
        let sizes = files.iter().map(|file| file.size as u64).collect();
        let mut report = ImportReport::default();
        let mut records = Vec::new();
        let mut sequence = 0;
        let mut planned = HashSet::new();
        // Validate templates and detect collisions before any copy writes.
        for item in items {
            if item.members.iter().all(|f| f.imported) {
                continue;
            }
            sequence += 1;
            for file in item.members.iter().filter(|file| !file.imported) {
                if cancelled(cancel) {
                    break;
                }
                let relative = copy
                    .as_ref()
                    .map(|(_, _, naming)| naming.relative(file, sequence))
                    .transpose()?;
                if let Some(path) = &relative {
                    if !planned.insert(path.to_string_lossy().to_lowercase()) {
                        return Err(format!("Multiple photos would be named {}. Include the name, sequence or extension.", path.display()).into());
                    }
                }
                records.push((file, relative));
            }
        }
        let mut pending = Vec::new();
        let (mut primary_files, mut backup_files) = match &copy {
            Some((primary, backup, _)) => (
                DestinationFiles::inspect(primary, &source_paths, &sizes, cancel),
                backup
                    .as_ref()
                    .map(|base| DestinationFiles::inspect(base, &source_paths, &sizes, cancel))
                    .unwrap_or_default(),
            ),
            None => (DestinationFiles::default(), DestinationFiles::default()),
        };
        if copy.is_none() {
            // Nothing is written here, so the files can be read side by side.
            let block = 2 * crate::parallel::workers();
            let budget = crate::parallel::ReadBudget::new();
            'blocks: for (number, files) in records.chunks(block).enumerate() {
                if cancelled(cancel) {
                    break;
                }
                progress(number * block, total);
                let read = crate::parallel::map(files, Some(cancel), |(file, _)| -> Result<_> {
                    let stat = validate_stamp(file)?;
                    // Declared before the bytes, so released after them.
                    let _claim = budget.claim(stat.len());
                    let mut content = Vec::with_capacity(stat.len() as usize);
                    let hash = stream(&file.path, &mut content, || check_cancel(cancel))?;
                    validate_stamp(file)?;
                    let record = FileRecord {
                        path: file.path.clone(),
                        hash,
                        size: i64::try_from(stat.len())?,
                        mtime_ns: stamp(&stat)?,
                        metadata: file.metadata.clone(),
                    };
                    // An error matters only if the photo is new.
                    let xmp = match ImportedXmp::sidecar(&file.path) {
                        Ok(None) => reader.xmp_in(&file.path, &content),
                        Ok(Some(_)) => Ok(None),
                        Err(error) => Err(error),
                    };
                    Ok((file.root.clone(), record, false, xmp))
                });
                for ((file, _), result) in files.iter().zip(read) {
                    match result {
                        Some(Ok(record)) => pending.push(record),
                        Some(Err(error)) if !cancelled(cancel) => report
                            .issues
                            .push(format!("{}: {error}", file.path.display())),
                        None | Some(Err(_)) => break 'blocks,
                    }
                }
            }
            records.clear();
        }
        for (number, (file, relative)) in records.into_iter().enumerate() {
            if cancelled(cancel) {
                break;
            }
            if number % 16 == 0 {
                progress(number, total);
            }
            let result = (|| -> Result<_> {
                let mut stat = validate_stamp(file)?;
                let hash = hash_cancellable(&file.path, cancel)?;
                validate_stamp(file)?;
                let mut duplicate = false;
                let mut path = file.path.clone();
                let mut root = file.root.clone();
                if let (Some((primary, backup, _)), Some(relative)) = (&copy, relative) {
                    let main = PreparedCopy::prepare(
                        file,
                        primary,
                        &relative,
                        hash,
                        cancel,
                        &mut primary_files,
                        &source_paths,
                    )?;
                    let spare = backup
                        .as_ref()
                        .map(|base| {
                            PreparedCopy::prepare(
                                file,
                                base,
                                &relative,
                                hash,
                                cancel,
                                &mut backup_files,
                                &source_paths,
                            )
                        })
                        .transpose()?;
                    validate_stamp(file)?;
                    check_cancel(cancel)?;
                    if let Some(spare) = spare {
                        let path = spare.path.clone();
                        if spare.publish(hash, stat.len())? {
                            backup_files.insert(path, stat.len(), hash);
                        }
                    }
                    path.clone_from(&main.path);
                    root.clone_from(primary);
                    duplicate = !main.publish(hash, stat.len())?;
                    if !duplicate {
                        primary_files.insert(path.clone(), stat.len(), hash);
                    }
                    stat = fs::metadata(&path)?;
                }
                Ok((
                    root,
                    FileRecord {
                        path,
                        hash,
                        size: i64::try_from(stat.len())?,
                        mtime_ns: stamp(&stat)?,
                        metadata: file.metadata.clone(),
                    },
                    duplicate,
                    Ok(None),
                ))
            })();
            match result {
                Ok(record) => pending.push(record),
                Err(error) if !cancelled(cancel) => report
                    .issues
                    .push(format!("{}: {error}", file.path.display())),
                Err(_) => break,
            }
        }
        report.cancelled = cancelled(cancel);
        if report.cancelled && copy.is_none() {
            return Ok(report);
        }
        progress(total, total);
        if pending.is_empty() {
            return Ok(report);
        }
        let tx = self.db.transaction()?;
        let mut roots = HashMap::new();
        for (root, record, duplicate, xmp) in pending {
            if copy.is_none() && cancelled(cancel) {
                report.cancelled = true;
                report.imported = 0;
                return Ok(report);
            }
            let rid = match roots.get(&root) {
                Some(&rid) => rid,
                None => {
                    let rid = root_id(&tx, &root)?;
                    roots.insert(root, rid);
                    rid
                }
            };
            let old: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM photos WHERE path=? AND hash=? AND size=? AND mtime_ns=? AND present=1)",
                params![path_text(&record.path)?, record.hash.as_bytes().as_slice(), record.size, record.mtime_ns],
                |r| r.get(0),
            )?;
            if !old {
                let id = upsert_photo(&tx, rid, &record, copy.is_none() && xmp.is_ok())?;
                match xmp {
                    Ok(Some(xmp)) => xmp.apply(&tx, id)?,
                    Ok(None) => {}
                    Err(error) => report.issues.push(crate::xmp_issue(&record.path, &error)),
                }
            }
            if duplicate || old {
                report.duplicates += 1;
            } else {
                report.imported += 1;
            }
        }
        timeline::regroup_db(&tx)?;
        report.cancelled |= cancelled(cancel);
        if report.cancelled && copy.is_none() {
            report.imported = 0;
            report.duplicates = 0;
        } else {
            tx.commit()?;
        }
        Ok(report)
    }
}

pub fn is_jpeg(path: &Path) -> bool {
    matches!(extension(path).as_str(), "jpg" | "jpeg")
}

pub fn source_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_else(|| OsStr::new(""))
        .to_string_lossy()
        .into_owned()
}

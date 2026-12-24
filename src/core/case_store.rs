//! Saved cases: one JSON per folder and problem in `~/.zch/.tc`.
//!
//! An entry is named `<stem>__<hash of the folder>.json`, so files with the
//! same name in different folders never share cases. It holds the problem,
//! the user's cases (`tests`), the samples as they were received
//! (`original`) and the real path of the source file.
//!
//! Versions up to 3.2 kept one `<stem>.json` per name for all folders. Those
//! old-format files are still read when a file has no entry yet, and are
//! never changed or deleted.

use std::{
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

use crate::{
    core::{
        ActiveProblem, Language, ReceivingTestCase,
        fs_ops::{FsOps, short_hash, url_from_header, write_atomic},
    },
    error::AppError,
};

/// Every extension `Language::from_path` knows.
const SOURCE_EXTENSIONS: [&str; 6] = ["cpp", "cc", "cxx", "c++", "py", "java"];

/// How many entries whose names collide can sit side by side.
const SLOTS: usize = 9;

/// How much of a source file is read to find its URL header.
const HEADER_BYTES: u64 = 64 * 1024;

/// Where a problem lives: its folder and the file name without extension.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Location {
    folder: PathBuf,
    stem: String,
}

impl Location {
    /// The location of `file`, with symlinks in its folder resolved.
    pub fn of(file: &Path) -> Self {
        Self::new(file.parent().unwrap_or(Path::new("")), &stem_of(file))
    }

    pub fn new(folder: &Path, stem: &str) -> Self {
        Self {
            folder: real_folder(folder),
            stem: stem.to_string(),
        }
    }

    /// The location an entry recorded, taken as written: its folder may be
    /// gone or may have become a symlink since.
    fn recorded(code_file: &Path) -> Self {
        Self {
            folder: code_file.parent().unwrap_or(Path::new("")).to_path_buf(),
            stem: stem_of(code_file),
        }
    }

    /// The entry's name without `.json`. Later slots only matter when two
    /// folders have the same hash, or when the first file is unreadable.
    fn slot_name(&self, slot: usize) -> String {
        let hash = short_hash(&self.folder.to_string_lossy());
        match slot {
            1 => format!("{}__{hash}", self.stem),
            n => format!("{}__{hash}_{n}", self.stem),
        }
    }

    /// Whether a source file is still here under any extension, reachable by
    /// this very path. An entry is only looked up by its real folder, so one
    /// whose folder is now a symlink (or differs in letter case) is as lost
    /// as one whose folder is gone. A path that cannot be checked counts as
    /// present: its cases must not be moved away.
    pub fn has_source(&self) -> bool {
        let present = SOURCE_EXTENSIONS.iter().any(|ext| {
            self.folder
                .join(format!("{}.{ext}", self.stem))
                .try_exists()
                .unwrap_or(true)
        });
        present && fs::canonicalize(&self.folder).map_or(true, |real| real == self.folder)
    }
}

/// One saved entry and the file it came from.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub problem: ActiveProblem,
}

impl Entry {
    pub fn location(&self) -> Location {
        Location::recorded(&self.problem.code_file)
    }

    /// Whether the cases may be the user's own work. Without the originals
    /// there is no telling, so the answer is yes.
    pub fn edited(&self) -> bool {
        self.problem
            .original
            .as_ref()
            .is_none_or(|original| !same_cases(original, &self.problem.test_cases))
    }
}

/// How an import found its cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    /// The received samples are the cases.
    Received,
    /// Cases from an old-format file were kept beside the new originals.
    KeptOld,
    /// The problem was already here; its cases were left alone.
    AlreadyHere { samples_changed: bool },
}

/// An imported problem, ready to show. Its source file is `code_file`.
pub struct Import {
    pub problem: ActiveProblem,
    pub kind: ImportKind,
    /// Another problem in the folder has this one's name, so the file got a
    /// longer one.
    pub name_was_taken: bool,
    /// Why the cases could not be saved; the problem still opens.
    pub save_error: Option<AppError>,
}

/// Who a name in a folder belongs to.
enum Owner {
    Nobody,
    /// A source file that says nothing about its problem.
    Unknown,
    /// A saved problem without a URL, or one that cannot be read.
    Anonymous,
    Url(String),
}

/// The name an import uses.
struct Claim {
    stem: String,
    /// The name already belongs to this URL.
    known: bool,
}

impl FsOps {
    // ------------------------------------------------------------------
    // Entries
    // ------------------------------------------------------------------

    fn slot_path(&self, location: &Location, slot: usize) -> PathBuf {
        self.tc_dir
            .join(format!("{}.json", location.slot_name(slot)))
    }

    /// The entry saved for `location`. The recorded path has to agree: two
    /// folders can share a hash, and must never load each other's cases.
    pub fn load_entry(&self, location: &Location) -> Option<Entry> {
        (1..=SLOTS)
            .map(|slot| self.slot_path(location, slot))
            .filter(|path| path.exists())
            .find_map(|path| {
                let problem = read_problem(&path).ok()?;
                let entry = Entry { path, problem };
                (entry.location() == *location).then_some(entry)
            })
    }

    /// Save a problem's cases under its source file's folder and name.
    pub fn save_cases(&self, problem: &ActiveProblem) -> Result<Entry, AppError> {
        let location = Location::of(&problem.code_file);
        let path = match self.load_entry(&location) {
            Some(entry) => entry.path,
            // Never write over a file that is someone else's or unreadable.
            None => (1..=SLOTS)
                .map(|slot| self.slot_path(&location, slot))
                .find(|path| !path.exists())
                .ok_or_else(|| AppError::Io("no free name for the saved cases".to_string()))?,
        };

        let mut stored = problem.clone();
        stored.name = location.stem.clone();
        stored.code_file = location
            .folder
            .join(problem.code_file.file_name().unwrap_or_default());
        let content = serde_json::to_string_pretty(&stored)
            .map_err(|error| AppError::ParseError(error.to_string()))?;
        write_atomic(&path, content.as_bytes()).map_err(|error| AppError::Io(error.to_string()))?;
        Ok(Entry {
            path,
            problem: stored,
        })
    }

    /// Every entry, in name order. Unreadable files and old-format files are
    /// left out.
    pub fn all_entries(&self) -> Vec<Entry> {
        let Ok(files) = fs::read_dir(&self.tc_dir) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension() == Some(OsStr::new("json")))
            .collect();
        paths.sort();
        paths
            .into_iter()
            .filter_map(|path| {
                let problem = read_problem(&path).ok()?;
                is_entry(&path, &problem).then_some(Entry { path, problem })
            })
            .collect()
    }

    /// Whether a file sits where this location's entry belongs but cannot be
    /// read.
    pub fn has_unreadable_entry(&self, location: &Location) -> bool {
        is_unreadable(&self.slot_path(location, 1))
    }

    /// The same for this name's old-format file.
    pub fn has_unreadable_old_format(&self, location: &Location) -> bool {
        is_unreadable(&self.old_format_path(&location.stem))
    }

    fn old_format_path(&self, stem: &str) -> PathBuf {
        self.tc_dir.join(format!("{stem}.json"))
    }

    /// The old-format file for `stem`, if there is a readable one.
    fn load_old_format(&self, stem: &str) -> Option<ActiveProblem> {
        let path = self.old_format_path(stem);
        let mut problem = read_problem(&path).ok()?;
        // `A__1234abcd.json` can also be the entry of `A` in some folder.
        if is_entry(&path, &problem) {
            return None;
        }
        problem.original = None;
        Some(problem)
    }

    // ------------------------------------------------------------------
    // Opening a file
    // ------------------------------------------------------------------

    /// The problem for a source file. When its folder has no entry yet, one
    /// is made from an old-format file or from another folder's originals.
    /// The error says why that new entry could not be saved.
    pub fn open_cases(&self, file: &Path) -> (ActiveProblem, Option<AppError>) {
        let location = Location::of(file);
        if let Some(entry) = self.load_entry(&location) {
            return (at_file(entry.problem, file), None);
        }

        let header = read_url_header(file);
        let found = self
            .cases_from_old_format(file, header.as_deref())
            .or_else(|| {
                // Reads every entry, so only when nothing nearer was found.
                let url = header.as_deref()?;
                let entries = self.all_entries();
                cases_from_same_url(file, url, entries.iter())
            });
        match found {
            Some(problem) => {
                let save_error = self.save_cases(&problem).err();
                (problem, save_error)
            }
            None => {
                let blank = ActiveProblem {
                    name: location.stem,
                    url: header.unwrap_or_default(),
                    time_limit: 0,
                    test_cases: Vec::new(),
                    original: None,
                    code_file: file.to_path_buf(),
                    checker: None,
                };
                (blank, None)
            }
        }
    }

    /// The cases an old-format file holds for `file`, unless the file's URL
    /// header names a different problem.
    pub fn cases_from_old_format(
        &self,
        file: &Path,
        header: Option<&str>,
    ) -> Option<ActiveProblem> {
        let mut old = self.load_old_format(&stem_of(file))?;
        if let Some(url) = header {
            if old.url.trim().is_empty() {
                // Early versions saved no URL.
                old.url = url.to_string();
            } else if !same_url(&old.url, url) {
                return None;
            }
        }
        Some(at_file(old, file))
    }

    // ------------------------------------------------------------------
    // Importing
    // ------------------------------------------------------------------

    /// Take in a received problem. One that already has an entry here keeps
    /// it: only what is missing is filled in.
    pub fn import_problem(
        &self,
        mut received: ActiveProblem,
        folder: &Path,
    ) -> Result<Import, AppError> {
        // A payload brings samples and nothing else: never a program to
        // execute, a claim about the originals or a path.
        received.checker = None;
        received.original = None;
        received.code_file = PathBuf::new();

        let claim = self.claim_name(&received.name, &received.url, folder);
        let name_was_taken = !claim.known && claim.stem != Self::sanitize_name(&received.name);
        received.name = claim.stem;
        let location = Location::new(folder, &received.name);
        let language = self.load_config().0.language;
        let existing = source_in(folder, &received.name, language);

        if let Some(entry) = self.load_entry(&location) {
            let file = match existing {
                Some(file) => file,
                None => self.write_code_file(&received, folder)?,
            };
            return Ok(self.keep_entry(entry, received, &file));
        }

        let old = existing.as_ref().and_then(|file| {
            let old = self.load_old_format(&received.name)?;
            let header = read_url_header(file);
            let url = if old.url.trim().is_empty() {
                header.as_deref().unwrap_or_default()
            } else {
                &old.url
            };
            (!received.url.is_empty() && same_url(url, &received.url)).then_some(old)
        });
        let file = match existing {
            // Already solved here in another language: open that file.
            Some(file) if claim.known && Language::from_path(&file) != Some(language) => file,
            _ => self.write_code_file(&received, folder)?,
        };

        let mut problem = at_file(received, &file);
        problem.original = Some(problem.test_cases.clone());
        let mut kind = ImportKind::Received;
        if let Some(old) = old {
            problem.checker = old.checker;
            if !old.test_cases.is_empty() {
                if !same_cases(&old.test_cases, &problem.test_cases) {
                    kind = ImportKind::KeptOld;
                }
                problem.test_cases = old.test_cases;
            }
        }
        let save_error = self.save_cases(&problem).err();
        Ok(Import {
            problem,
            kind,
            name_was_taken,
            save_error,
        })
    }

    /// The problem was imported here before: its saved cases win, and the
    /// entry is only written when something in it was missing.
    fn keep_entry(&self, entry: Entry, received: ActiveProblem, file: &Path) -> Import {
        let mut problem = at_file(entry.problem, file);
        let mut filled = false;
        let mut samples_changed = false;

        match &problem.original {
            Some(original) if !original.is_empty() || received.test_cases.is_empty() => {
                samples_changed = !same_cases(original, &received.test_cases);
            }
            // Unknown, or recorded as "none" while the site has samples.
            _ => {
                problem.original = Some(received.test_cases.clone());
                filled = true;
            }
        }
        let mut kind = ImportKind::AlreadyHere { samples_changed };
        if problem.test_cases.is_empty() && !received.test_cases.is_empty() {
            problem.test_cases = received.test_cases;
            kind = ImportKind::Received;
            filled = true;
        }
        if problem.url.is_empty() {
            problem.url = received.url;
            filled = true;
        }
        if problem.time_limit == 0 && received.time_limit != 0 {
            problem.time_limit = received.time_limit;
            filled = true;
        }

        let save_error = if filled {
            self.save_cases(&problem).err()
        } else {
            None
        };
        Import {
            problem,
            kind,
            name_was_taken: false,
            save_error,
        }
    }

    /// The file name (without extension) for a problem imported into
    /// `folder`. A name only has to be unique there.
    fn claim_name(&self, name: &str, url: &str, folder: &Path) -> Claim {
        let base = Self::sanitize_name(name);

        // Problems without a URL cannot be told apart, so each one gets its
        // own numbered name: two with the same name are not duplicates.
        if url.is_empty() {
            let stem = std::iter::once(base.clone())
                .chain((2..).map(|counter| format!("{base}__{counter}")))
                .find(|stem| !self.name_taken(stem, folder))
                .unwrap_or(base);
            return Claim { stem, known: false };
        }

        // The plain name, then one with the contest number (a hash of the URL
        // on other sites), then numbered ones for files copied by hand.
        let hashed = format!("{base}__{}", short_hash(url));
        let suffixed = codeforces_problem(&url.trim().to_lowercase()).map_or_else(
            || hashed.clone(),
            |(contest, _)| format!("{base}__{contest}"),
        );
        let names = || {
            [base.clone(), suffixed.clone()]
                .into_iter()
                .chain((2..).map(|counter| format!("{suffixed}_{counter}")))
        };
        let is_ours = |stem: &str| matches!(self.owner(&Location::new(folder, stem)), Owner::Url(owner) if same_url(&owner, url));
        let known = names()
            .take(3)
            // Older versions used the hash for every site.
            .chain([hashed.clone()])
            .find(|stem| is_ours(stem))
            // The user may have renamed the file; its header still tells.
            .or_else(|| {
                sources_with_url(folder, url)
                    .into_iter()
                    .find(|stem| is_ours(stem))
            });
        if let Some(stem) = known {
            return Claim { stem, known: true };
        }
        let stem = names()
            .find(|stem| {
                matches!(
                    self.owner(&Location::new(folder, stem)),
                    Owner::Nobody | Owner::Unknown
                )
            })
            .unwrap_or(suffixed);
        Claim { stem, known: false }
    }

    /// Whether a problem without a URL has to look for another name.
    fn name_taken(&self, stem: &str, folder: &Path) -> bool {
        let location = Location::new(folder, stem);
        self.old_format_path(stem).exists()
            || self.load_entry(&location).is_some()
            || self.binary_dir.join(stem).exists()
            || folder.join(format!("{stem}.class")).exists()
            || source_in(folder, stem, Language::Cpp).is_some()
    }

    fn owner(&self, location: &Location) -> Owner {
        let header = || {
            SOURCE_EXTENSIONS.iter().find_map(|ext| {
                read_url_header(&location.folder.join(format!("{}.{ext}", location.stem)))
            })
        };
        // The saved URL is the one that counts; a header only fills a gap.
        if let Some(entry) = self.load_entry(location) {
            let url = Some(entry.problem.url).filter(|url| !url.is_empty());
            return url.or_else(header).map_or(Owner::Anonymous, Owner::Url);
        }
        if source_in(&location.folder, &location.stem, Language::Cpp).is_none() {
            return Owner::Nobody;
        }
        if let Some(url) = header() {
            return Owner::Url(url);
        }
        if !self.old_format_path(&location.stem).exists() {
            return Owner::Unknown;
        }
        match self.load_old_format(&location.stem) {
            Some(old) if !old.url.is_empty() => Owner::Url(old.url),
            _ => Owner::Anonymous,
        }
    }
}

/// Cases for `file` taken from another folder's entry for the same URL: the
/// originals, not what was edited there. Entries that know their originals
/// come first, then ones whose source file still exists.
pub fn cases_from_same_url<'a>(
    file: &Path,
    url: &str,
    entries: impl Iterator<Item = &'a Entry>,
) -> Option<ActiveProblem> {
    let source = entries
        .filter(|entry| same_url(&entry.problem.url, url))
        .min_by_key(|entry| {
            let unknown = entry.problem.original.is_none();
            (unknown, !entry.location().has_source())
        })?;
    let mut problem = at_file(source.problem.clone(), file);
    if let Some(original) = &problem.original {
        problem.test_cases = original.clone();
    }
    Some(problem)
}

/// `problem` as it is known at `file`.
pub fn at_file(mut problem: ActiveProblem, file: &Path) -> ActiveProblem {
    problem.name = stem_of(file);
    problem.code_file = file.to_path_buf();
    problem
}

/// Whether two lists hold the same cases, ignoring whitespace at the end of
/// lines and blank lines at the end of a case.
pub fn same_cases(a: &[ReceivingTestCase], b: &[ReceivingTestCase]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            same_text(&a.input, &b.input) && same_text(&a.expected_output, &b.expected_output)
        })
}

fn same_text(a: &str, b: &str) -> bool {
    // Checked on every frame for the key hints, so take the quick way first.
    a == b
        || a.trim_end()
            .lines()
            .map(str::trim_end)
            .eq(b.trim_end().lines().map(str::trim_end))
}

/// Whether two URLs lead to the same problem, however they are written.
pub fn same_url(a: &str, b: &str) -> bool {
    problem_key(a) == problem_key(b)
}

/// What tells a problem apart from every other. A Codeforces problem is its
/// contest and letter, whether it was opened from the contest, a group or
/// the problemset. Elsewhere it is the URL, without the parts that vary.
pub fn problem_key(url: &str) -> String {
    let url = url.trim().to_lowercase();
    if let Some((contest, letter)) = codeforces_problem(&url) {
        return format!("codeforces {contest} {letter}");
    }
    let url = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    url.strip_prefix("www.")
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_string()
}

/// The contest and problem letter in a lowercase Codeforces URL.
fn codeforces_problem(url: &str) -> Option<(&str, &str)> {
    let (_, rest) = url.split_once("://")?;
    let mut parts = rest.split(['?', '#']).next()?.split('/');
    let host = parts.next()?;
    if host != "codeforces.com" && !host.ends_with(".codeforces.com") {
        return None;
    }
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let found = parts.windows(4).find_map(|part| match part {
        ["contest" | "gym", contest, "problem", letter] => Some((*contest, *letter)),
        ["problemset", "problem", contest, letter] => Some((*contest, *letter)),
        _ => None,
    });
    found.filter(|(contest, _)| contest.bytes().all(|b| b.is_ascii_digit()))
}

/// The URL header of a source file, reading no further than it has to.
pub fn read_url_header(file: &Path) -> Option<String> {
    let mut reader = BufReader::new(fs::File::open(file).ok()?.take(HEADER_BYTES));
    let mut head = Vec::new();
    for _ in 0..5 {
        reader.read_until(b'\n', &mut head).ok()?;
    }
    url_from_header(&String::from_utf8_lossy(&head)).filter(|url| !url.is_empty())
}

fn stem_of(file: &Path) -> String {
    file.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "problem".to_string())
}

/// The source file for `stem` in `folder`, preferring the selected language.
fn source_in(folder: &Path, stem: &str, language: Language) -> Option<PathBuf> {
    std::iter::once(language.ext())
        .chain(SOURCE_EXTENSIONS)
        .map(|ext| folder.join(format!("{stem}.{ext}")))
        .find(|file| file.exists())
}

/// The names of the source files in `folder` whose header is `url`.
fn sources_with_url(folder: &Path, url: &str) -> Vec<String> {
    let Ok(files) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut stems: Vec<String> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| Language::from_path(path).is_some())
        .filter(|path| read_url_header(path).is_some_and(|header| same_url(&header, url)))
        .map(|path| stem_of(&path))
        .collect();
    stems.sort();
    stems
}

fn read_problem(path: &Path) -> Result<ActiveProblem, AppError> {
    let content = fs::read_to_string(path).map_err(|error| AppError::Io(error.to_string()))?;
    serde_json::from_str(&content).map_err(|error| AppError::ParseError(error.to_string()))
}

fn is_unreadable(path: &Path) -> bool {
    path.exists() && read_problem(path).is_err()
}

/// Whether a saved file is an entry rather than an old-format file: an
/// entry's name follows from the path it recorded.
fn is_entry(path: &Path, problem: &ActiveProblem) -> bool {
    let location = Location::recorded(&problem.code_file);
    let name = stem_of(path);
    (1..=SLOTS).any(|slot| location.slot_name(slot) == name)
}

/// `folder` with symlinks resolved. The part that no longer exists is kept
/// as written, so a folder deleted while its problem is open still maps to
/// the same entry.
fn real_folder(folder: &Path) -> PathBuf {
    let absolute = std::path::absolute(folder)
        .or_else(|_| std::env::current_dir())
        .unwrap_or_else(|_| folder.to_path_buf());
    absolute
        .ancestors()
        .find_map(|ancestor| {
            let real = fs::canonicalize(ancestor).ok()?;
            let rest = absolute.strip_prefix(ancestor).ok()?;
            // Joining an empty path would add a trailing slash.
            Some(if rest.as_os_str().is_empty() {
                real
            } else {
                real.join(rest)
            })
        })
        .unwrap_or(absolute)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Checker, UserConfig};

    const URL_A: &str = "https://codeforces.com/contest/1/problem/A";
    const URL_B: &str = "https://codeforces.com/contest/2/problem/A";

    fn setup(tag: &str) -> (FsOps, PathBuf) {
        let root = std::env::temp_dir().join(format!("zch_store_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let ops = FsOps::with_root(root.join("zch"));
        fs::create_dir_all(root.join("one")).unwrap();
        fs::create_dir_all(root.join("two")).unwrap();
        (ops, root)
    }

    fn cases(inputs: &[&str]) -> Vec<ReceivingTestCase> {
        inputs
            .iter()
            .map(|input| ReceivingTestCase {
                input: input.to_string(),
                expected_output: input.to_string(),
            })
            .collect()
    }

    fn received(name: &str, url: &str, inputs: &[&str]) -> ActiveProblem {
        ActiveProblem {
            name: name.into(),
            url: url.into(),
            time_limit: 1000,
            test_cases: cases(inputs),
            original: None,
            code_file: PathBuf::new(),
            checker: None,
        }
    }

    fn inputs(problem: &ActiveProblem) -> Vec<&str> {
        problem
            .test_cases
            .iter()
            .map(|case| case.input.as_str())
            .collect()
    }

    fn import(ops: &FsOps, problem: ActiveProblem, folder: &Path) -> Import {
        let import = ops.import_problem(problem, folder).unwrap();
        assert!(import.save_error.is_none());
        import
    }

    fn edit(ops: &FsOps, problem: &ActiveProblem, inputs: &[&str]) {
        let mut edited = problem.clone();
        edited.test_cases = cases(inputs);
        ops.save_cases(&edited).unwrap();
    }

    fn write_old_format(ops: &FsOps, stem: &str, url: &str, inputs: &[&str]) -> PathBuf {
        let path = ops.tc_dir.join(format!("{stem}.json"));
        let problem = received(stem, url, inputs);
        fs::write(&path, serde_json::to_string(&problem).unwrap()).unwrap();
        path
    }

    fn write_source(folder: &Path, name: &str, url: &str) -> PathBuf {
        let path = folder.join(name);
        fs::write(&path, format!("// URL: {url}\nint main() {{}}\n")).unwrap();
        path
    }

    fn saved_files(ops: &FsOps) -> usize {
        fs::read_dir(&ops.tc_dir).unwrap().count()
    }

    #[test]
    fn an_entry_is_named_after_its_real_folder_and_records_its_path() {
        let (ops, root) = setup("naming");
        let import = import(&ops, received("A. Sum", URL_A, &["1"]), &root.join("one"));
        let folder = fs::canonicalize(root.join("one")).unwrap();
        let entry = ops
            .load_entry(&Location::of(&import.problem.code_file))
            .unwrap();
        assert_eq!(
            entry.path.file_name().unwrap().to_string_lossy(),
            format!("A__Sum__{}.json", short_hash(&folder.to_string_lossy()))
        );
        assert_eq!(entry.problem.code_file, folder.join("A__Sum.cpp"));
        assert!(same_cases(
            entry.problem.original.as_ref().unwrap(),
            &cases(&["1"])
        ));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn same_named_files_in_two_folders_keep_their_own_cases_and_urls() {
        let (ops, root) = setup("two_folders");
        let one = import(&ops, received("A. Sum", URL_A, &["1"]), &root.join("one")).problem;
        let two = import(&ops, received("A. Sum", URL_B, &["2"]), &root.join("two")).problem;
        assert_eq!(one.name, "A__Sum");
        assert_eq!(
            two.name, "A__Sum",
            "a name only has to be unique per folder"
        );

        edit(&ops, &one, &["1", "mine"]);
        let one = ops.open_cases(&one.code_file).0;
        let two = ops.open_cases(&two.code_file).0;
        assert_eq!((inputs(&one), one.url.as_str()), (vec!["1", "mine"], URL_A));
        assert_eq!((inputs(&two), two.url.as_str()), (vec!["2"], URL_B));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_same_problem_is_recognised_however_its_url_is_written() {
        let same = [
            "https://codeforces.com/group/8gHl/contest/743439/problem/H",
            "https://codeforces.com/group/8gHl/contest/743439/problem/h",
            "https://codeforces.com/contest/743439/problem/H?locale=en",
            "http://m1.codeforces.com/contest/743439/problem/H/",
            "https://codeforces.com/problemset/problem/743439/H",
            "https://www.codeforces.com/gym/743439/problem/H#top",
        ];
        for url in same {
            assert!(same_url(same[0], url), "{url}");
        }
        for url in [
            "https://codeforces.com/contest/743439/problem/H1",
            "https://codeforces.com/contest/743438/problem/H",
            "https://evilcodeforces.com/contest/743439/problem/H",
            "",
        ] {
            assert!(!same_url(same[0], url), "{url}");
        }
        assert!(same_url(
            "https://cses.fi/problemset/task/1068",
            "http://www.cses.fi/problemset/task/1068/ "
        ));
        assert!(!same_url(
            "https://x.org/show?id=1",
            "https://x.org/show?id=2"
        ));
    }

    /// The file needs no URL header: the saved URL is enough.
    #[test]
    fn importing_again_through_another_link_opens_the_same_file() {
        let (ops, root) = setup("other_link");
        let folder = root.join("one");
        let lower = "https://codeforces.com/group/g/contest/1/problem/a";
        let first = import(&ops, received("A. Sum", lower, &["1"]), &folder).problem;
        fs::write(&first.code_file, "int main() {}\n").unwrap();
        edit(&ops, &first, &["1", "mine"]);

        let again = import(&ops, received("A. Sum", URL_A, &["1"]), &folder);
        assert_eq!(again.problem.code_file, first.code_file);
        assert_eq!(inputs(&again.problem), ["1", "mine"]);
        assert!(!again.name_was_taken);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        // Another contest is another problem, and says so.
        let other = import(&ops, received("A. Sum", URL_B, &["2"]), &folder);
        assert!(other.name_was_taken);
        let other = import(&ops, received("A. Sum", URL_B, &["2"]), &folder);
        assert_eq!(other.problem.name, "A__Sum__2");
        assert!(!other.name_was_taken, "its own file this time");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_symlinked_folder_finds_the_same_entry() {
        let (ops, root) = setup("symlink");
        let problem = import(&ops, received("A", URL_A, &["1"]), &root.join("one")).problem;
        edit(&ops, &problem, &["1", "mine"]);
        let link = root.join("link");
        std::os::unix::fs::symlink(root.join("one"), &link).unwrap();

        let opened = ops.open_cases(&link.join("A.cpp")).0;
        assert_eq!(inputs(&opened), ["1", "mine"]);
        import(&ops, received("A", URL_A, &["1"]), &link);
        assert_eq!(saved_files(&ops), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_hash_collision_never_loads_or_overwrites_another_folder() {
        let (ops, root) = setup("collision");
        let file = write_source(&root.join("one"), "A.cpp", URL_A);
        let location = Location::of(&file);
        // Someone else's entry sits where this one belongs.
        let mut foreign = received("A", URL_B, &["theirs"]);
        foreign.code_file = PathBuf::from("/elsewhere/A.cpp");
        let taken = ops.slot_path(&location, 1);
        fs::write(&taken, serde_json::to_string(&foreign).unwrap()).unwrap();

        assert!(ops.load_entry(&location).is_none());
        import(&ops, received("A", URL_A, &["mine"]), &root.join("one"));
        assert_eq!(
            inputs(&ops.load_entry(&location).unwrap().problem),
            ["mine"]
        );
        assert_eq!(inputs(&read_problem(&taken).unwrap()), ["theirs"]);

        // With the other one gone, the second slot is still found.
        fs::remove_file(&taken).unwrap();
        assert!(ops.load_entry(&location).is_some());
        assert_eq!(ops.all_entries().len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reimport_only_fills_what_is_missing() {
        let (ops, root) = setup("fill");
        let one = root.join("one");
        let file = write_source(&one, "A.cpp", URL_A);

        // The originals are unknown: they are filled in, the cases stay.
        let mut problem = at_file(received("A", URL_A, &["mine"]), &file);
        ops.save_cases(&problem).unwrap();
        let import_1 = import(&ops, received("A", URL_A, &["1"]), &one);
        assert_eq!(
            import_1.kind,
            ImportKind::AlreadyHere {
                samples_changed: false
            }
        );
        let stored = ops.load_entry(&Location::of(&file)).unwrap();
        assert_eq!(inputs(&stored.problem), ["mine"]);
        assert!(same_cases(
            &stored.problem.original.unwrap(),
            &cases(&["1"])
        ));

        // No cases at all: the received ones are taken.
        problem.test_cases.clear();
        problem.original = Some(cases(&["1"]));
        ops.save_cases(&problem).unwrap();
        let import_2 = import(&ops, received("A", URL_A, &["1"]), &one);
        assert_eq!(import_2.kind, ImportKind::Received);
        assert_eq!(inputs(&import_2.problem), ["1"]);
        assert_eq!(saved_files(&ops), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reimport_leaves_the_source_file_alone() {
        let (ops, root) = setup("source_untouched");
        let one = root.join("one");
        let file = import(&ops, received("A", URL_A, &["1"]), &one)
            .problem
            .code_file;
        // Even without its header, and with another language selected.
        fs::write(&file, "int main() { return 7; }\n").unwrap();
        ops.save_config(&UserConfig {
            language: Language::Python,
            ..Default::default()
        });
        let again = import(&ops, received("A", URL_A, &["1"]), &one).problem;
        assert_eq!(again.code_file, file);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "int main() { return 7; }\n"
        );
        assert_eq!(fs::read_dir(&one).unwrap().count(), 1);

        // A deleted source is made again, and still gets the saved cases.
        edit(&ops, &again, &["1", "mine"]);
        fs::remove_file(&file).unwrap();
        let back = import(&ops, received("A", URL_A, &["1"]), &one).problem;
        assert!(back.code_file.exists());
        assert_eq!(inputs(&back), ["1", "mine"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_taken_name_gets_the_url_suffix_and_keeps_it() {
        let (ops, root) = setup("suffix");
        let one = root.join("one");
        import(&ops, received("A. Sum", URL_A, &["1"]), &one);
        let second = import(&ops, received("A. Sum", URL_B, &["2"]), &one).problem;
        assert_eq!(second.name, "A__Sum__2", "named after its contest");
        let again = import(&ops, received("A. Sum", URL_B, &["2"]), &one).problem;
        assert_eq!(again.code_file, second.code_file);
        assert_eq!(fs::read_dir(&one).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reimport_finds_a_file_that_already_carries_a_suffix() {
        let (ops, root) = setup("old_suffix");
        let one = root.join("one");
        // From the old scheme, where another folder had taken the plain name.
        let stem = format!("A__Sum__{}", short_hash(URL_A));
        let file = write_source(&one, &format!("{stem}.cpp"), URL_A);
        write_old_format(&ops, &stem, URL_A, &["1", "mine"]);

        let first = import(&ops, received("A. Sum", URL_A, &["1"]), &one);
        assert_eq!(first.problem.code_file, file);
        assert_eq!(first.kind, ImportKind::KeptOld);
        assert_eq!(inputs(&first.problem), ["1", "mine"]);

        // A file the user renamed is known by its header.
        let renamed = write_source(&root.join("two"), "my_sum.cpp", URL_B);
        let import_2 = import(&ops, received("A. Sum", URL_B, &["2"]), &root.join("two"));
        assert_eq!(import_2.problem.code_file, renamed);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_is_not_taken_over_from_an_unrelated_file() {
        let (ops, root) = setup("unrelated");
        let one = root.join("one");
        // No header, but its old-format file says it is a different problem.
        fs::write(one.join("A.cpp"), "int main() {}\n").unwrap();
        write_old_format(&ops, "A", "", &["theirs"]);
        let problem = import(&ops, received("A", URL_A, &["1"]), &one).problem;
        assert_eq!(problem.name, "A__1");
        assert_eq!(
            fs::read_to_string(one.join("A.cpp")).unwrap(),
            "int main() {}\n"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn importing_beside_an_old_format_file_keeps_its_cases_and_learns_the_originals() {
        let (ops, root) = setup("import_old");
        let old = write_old_format(&ops, "A", URL_A, &["1", "mine"]);
        let before = fs::read(&old).unwrap();

        // Without the source file here, the payload is all there is.
        let fresh = import(&ops, received("A", URL_A, &["1"]), &root.join("two"));
        assert_eq!(fresh.kind, ImportKind::Received);
        assert_eq!(inputs(&fresh.problem), ["1"]);

        write_source(&root.join("one"), "A.cpp", URL_A);
        let import = import(&ops, received("A", URL_A, &["1"]), &root.join("one"));
        assert_eq!(import.kind, ImportKind::KeptOld);
        assert_eq!(inputs(&import.problem), ["1", "mine"]);
        assert!(same_cases(
            &import.problem.original.unwrap(),
            &cases(&["1"])
        ));
        assert_eq!(fs::read(&old).unwrap(), before);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn opening_falls_back_to_the_old_format_unless_the_url_disagrees() {
        let (ops, root) = setup("open_old");
        let old = write_old_format(&ops, "A", URL_A, &["1", "mine"]);

        let file = write_source(&root.join("one"), "A.cpp", URL_A);
        let opened = ops.open_cases(&file).0;
        assert_eq!(inputs(&opened), ["1", "mine"]);
        assert!(opened.original.is_none());
        assert!(ops.load_entry(&Location::of(&file)).is_some(), "saved");

        let other = write_source(&root.join("two"), "A.cpp", URL_B);
        let opened = ops.open_cases(&other).0;
        assert!(opened.test_cases.is_empty());
        assert_eq!(opened.url, URL_B);
        assert!(
            ops.load_entry(&Location::of(&other)).is_none(),
            "nothing found, nothing saved"
        );
        assert!(old.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn opening_copies_the_originals_of_the_same_url_not_the_edited_cases() {
        let (ops, root) = setup("open_copy");
        let one = import(&ops, received("A", URL_A, &["1"]), &root.join("one")).problem;
        edit(&ops, &one, &["1", "mine"]);

        // Another file name: the URL is what counts.
        let file = write_source(&root.join("two"), "B.cpp", URL_A);
        let opened = ops.open_cases(&file).0;
        assert_eq!(inputs(&opened), ["1"]);
        assert_eq!(opened.name, "B");
        assert_eq!(
            inputs(&ops.open_cases(&one.code_file).0),
            ["1", "mine"],
            "the other folder keeps its cases"
        );

        // The same name with another URL shares nothing.
        fs::create_dir_all(root.join("three")).unwrap();
        let stranger = write_source(&root.join("three"), "A.cpp", URL_B);
        assert!(ops.open_cases(&stranger).0.test_cases.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_payload_never_sets_the_checker_and_a_saved_one_stays() {
        let (ops, root) = setup("checker");
        let one = root.join("one");
        let mut payload = received("A", URL_A, &["1"]);
        payload.checker = Some(Checker::Lines);
        payload.original = Some(cases(&["fake"]));
        payload.code_file = PathBuf::from("/etc/passwd");
        let mut problem = import(&ops, payload.clone(), &one).problem;
        assert!(problem.checker.is_none());
        assert!(same_cases(
            problem.original.as_ref().unwrap(),
            &cases(&["1"])
        ));
        assert_eq!(problem.code_file, one.join("A.cpp"));

        problem.checker = Some(Checker::CaseInsensitive);
        ops.save_cases(&problem).unwrap();
        let again = import(&ops, payload, &one).problem;
        assert_eq!(again.checker, Some(Checker::CaseInsensitive));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unreadable_files_are_left_alone() {
        let (ops, root) = setup("corrupt");
        let file = write_source(&root.join("one"), "A.cpp", URL_A);
        let corrupt = ops.slot_path(&Location::of(&file), 1);
        fs::write(&corrupt, "{ not json").unwrap();
        fs::write(ops.tc_dir.join("A.json"), b"\xff\xfe").unwrap();

        assert!(ops.open_cases(&file).0.test_cases.is_empty());
        let problem = import(&ops, received("A", URL_A, &["1"]), &root.join("one")).problem;
        assert_eq!(inputs(&ops.open_cases(&problem.code_file).0), ["1"]);
        assert_eq!(fs::read_to_string(&corrupt).unwrap(), "{ not json");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cases_compare_without_trailing_whitespace() {
        let a = cases(&["1 2 \r\n3\n\n"]);
        assert!(same_cases(&a, &cases(&["1 2\n3"])));
        assert!(!same_cases(&a, &cases(&["1 2\n 3"])));
        assert!(!same_cases(&a, &[]));
    }
}

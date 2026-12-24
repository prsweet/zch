//! `zch sync`: link source files with their saved cases again after a folder
//! was moved or renamed, and convert old-format files.

use std::{
    collections::HashMap,
    fmt, fs,
    path::{Path, PathBuf},
};

use crate::core::{
    ActiveProblem, Language,
    case_store::{
        Entry, Location, at_file, cases_from_same_url, problem_key, read_url_header, same_cases,
    },
    fs_ops::FsOps,
};

/// Folders that never hold solutions but can hold very many files.
const SKIPPED_FOLDERS: [&str; 3] = ["Library", "node_modules", "target"];

/// What a sync did.
#[derive(Debug, Default)]
pub struct SyncReport {
    pub linked: usize,
    pub fine: usize,
    pub skipped: Vec<(PathBuf, String)>,
}

impl fmt::Display for SyncReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "linked {} · already fine {} · skipped {}",
            self.linked,
            self.fine,
            self.skipped.len()
        )?;
        for (path, reason) in &self.skipped {
            write!(f, "\n  {} — {reason}", path.display())?;
        }
        Ok(())
    }
}

enum Outcome {
    Linked,
    Fine,
    Skipped(String),
}

/// Every entry, read once, findable by place and by URL.
struct Index {
    /// `None` once an entry was moved away.
    entries: Vec<Option<Entry>>,
    by_place: HashMap<Location, usize>,
    by_url: HashMap<String, Vec<usize>>,
}

impl Index {
    fn new(entries: Vec<Entry>) -> Self {
        let mut index = Self {
            entries: Vec::with_capacity(entries.len()),
            by_place: HashMap::new(),
            by_url: HashMap::new(),
        };
        for entry in entries {
            index.add(entry);
        }
        index
    }

    fn add(&mut self, entry: Entry) {
        let position = self.entries.len();
        self.by_place.insert(entry.location(), position);
        let url = entry.problem.url.trim();
        if !url.is_empty() {
            self.by_url
                .entry(problem_key(url))
                .or_default()
                .push(position);
        }
        self.entries.push(Some(entry));
    }

    fn at(&self, location: &Location) -> Option<&Entry> {
        self.entries[*self.by_place.get(location)?].as_ref()
    }

    /// The entries for `url` that are not `here`, with their positions.
    fn elsewhere<'a>(
        &'a self,
        url: &str,
        here: &'a Location,
    ) -> impl Iterator<Item = (usize, &'a Entry)> {
        self.by_url
            .get(&problem_key(url))
            .into_iter()
            .flatten()
            .filter_map(|position| Some((*position, self.entries[*position].as_ref()?)))
            .filter(move |(_, entry)| entry.location() != *here)
    }
}

/// Link every source file under `folder` with its cases.
pub fn sync(fs_ops: &FsOps, folder: &Path) -> std::io::Result<SyncReport> {
    let folder = fs::canonicalize(folder)?;
    // Reading the folder itself has to work; below it, trouble is reported.
    fs::read_dir(&folder)?;

    let mut report = SyncReport::default();
    let mut files = Vec::new();
    collect_sources(&folder, &mut files, &mut report.skipped);

    let mut index = Index::new(fs_ops.all_entries());
    for (location, file, header) in by_location(files) {
        match link(fs_ops, &mut index, &location, &file, header) {
            Outcome::Linked => report.linked += 1,
            Outcome::Fine => report.fine += 1,
            Outcome::Skipped(reason) => report.skipped.push((file, reason)),
        }
    }
    Ok(report)
}

fn link(
    fs_ops: &FsOps,
    index: &mut Index,
    location: &Location,
    file: &Path,
    header: Option<String>,
) -> Outcome {
    let here = index.at(location);
    if here.is_some_and(Entry::edited) {
        return Outcome::Fine;
    }
    if here.is_none() && fs_ops.has_unreadable_entry(location) {
        return Outcome::Skipped("its saved cases cannot be read".to_string());
    }

    // The saved URL counts before the header, as it does for submitting.
    let url = here
        .map(|entry| entry.problem.url.clone())
        .filter(|url| !url.is_empty())
        .or(header);

    // Cases left behind by a folder that was moved, renamed or deleted.
    let lost: Vec<(usize, &Entry)> = url
        .iter()
        .flat_map(|url| index.elsewhere(url, location))
        .filter(|(_, entry)| !entry.location().has_source())
        .collect();
    if let Some((_, first)) = lost.first() {
        let cases = &first.problem.test_cases;
        let all_same = lost
            .iter()
            .all(|(_, entry)| same_cases(&entry.problem.test_cases, cases));
        if !all_same {
            return Outcome::Skipped(format!("{} saved copies with different cases", lost.len()));
        }
        // Of several equal copies one is enough, and the rest stay. Without
        // this check they would be linked again on every sync.
        let nothing_new =
            lost.len() > 1 && here.is_some_and(|here| same_cases(&here.problem.test_cases, cases));
        if !nothing_new {
            let (position, entry) = *lost
                .iter()
                .find(|(_, entry)| entry.problem.original.is_some())
                .unwrap_or(&lost[0]);
            let mut problem = at_file(entry.problem.clone(), file);
            // A checker set here by hand is the user's own work too.
            if let Some(checker) = here.and_then(|here| here.problem.checker.clone()) {
                problem.checker = Some(checker);
            }
            return move_entry(fs_ops, index, position, &problem);
        }
    }
    if here.is_some() {
        return Outcome::Fine;
    }

    let found = fs_ops
        .cases_from_old_format(file, url.as_deref())
        .or_else(|| {
            let url = url.as_deref()?;
            let entries = index.elsewhere(url, location).map(|(_, entry)| entry);
            cases_from_same_url(file, url, entries)
        });
    match found {
        Some(problem) => match fs_ops.save_cases(&problem) {
            Ok(entry) => {
                index.add(entry);
                Outcome::Linked
            }
            Err(error) => Outcome::Skipped(format!("cannot save its cases: {error}")),
        },
        None if fs_ops.has_unreadable_old_format(location) => {
            Outcome::Skipped("its saved cases cannot be read".to_string())
        }
        None if url.is_none() => Outcome::Skipped("no URL".to_string()),
        None => Outcome::Skipped("no saved cases for its URL".to_string()),
    }
}

/// Write the entry at its new place first, so a failure in between leaves two
/// copies rather than none.
fn move_entry(
    fs_ops: &FsOps,
    index: &mut Index,
    position: usize,
    problem: &ActiveProblem,
) -> Outcome {
    let moved = match fs_ops.save_cases(problem) {
        Ok(entry) => entry,
        Err(error) => return Outcome::Skipped(format!("cannot save its cases: {error}")),
    };
    index.add(moved);
    match index.entries[position]
        .take()
        .map(|old| fs::remove_file(&old.path))
    {
        Some(Err(error)) => Outcome::Skipped(format!(
            "its cases were linked, but the old copy stays: {error}"
        )),
        _ => Outcome::Linked,
    }
}

/// One item per folder and name: `A.cpp` and `A.py` side by side share their
/// cases. Of such files the one with a URL header speaks for both.
fn by_location(files: Vec<PathBuf>) -> Vec<(Location, PathBuf, Option<String>)> {
    let mut found: Vec<(Location, PathBuf, Option<String>)> = Vec::new();
    let mut seen: HashMap<Location, usize> = HashMap::new();
    for file in files {
        let location = Location::of(&file);
        let header = read_url_header(&file);
        match seen.get(&location) {
            Some(&position) => {
                if found[position].2.is_none() && header.is_some() {
                    found[position] = (location, file, header);
                }
            }
            None => {
                seen.insert(location.clone(), found.len());
                found.push((location, file, header));
            }
        }
    }
    found
}

/// Source files under `folder` in name order. Hidden files are left out: on
/// some disks macOS keeps a `._A.cpp` beside every `A.cpp`.
fn collect_sources(
    folder: &Path,
    files: &mut Vec<PathBuf>,
    unreadable: &mut Vec<(PathBuf, String)>,
) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            unreadable.push((
                folder.to_path_buf(),
                format!("cannot read the folder: {error}"),
            ));
            return;
        }
    };
    let mut entries: Vec<fs::DirEntry> = entries.flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Does not follow symlinks, so a linked folder is not a folder here.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            if !SKIPPED_FOLDERS.contains(&name.as_str()) {
                collect_sources(&path, files, unreadable);
            }
        } else if Language::from_path(&path).is_some() && path.is_file() {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Checker, ReceivingTestCase};

    /// A temporary `~/.zch` and a problems folder, both under one root.
    struct Setup {
        root: PathBuf,
        ops: FsOps,
    }

    impl Setup {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("zch_sync_{tag}_{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let ops = FsOps::with_root(root.join("zch"));
            fs::create_dir_all(root.join("cp")).unwrap();
            // Real paths, to compare with what a report lists.
            let root = fs::canonicalize(root).unwrap();
            Self { root, ops }
        }

        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.root.join("cp").join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        }

        /// Import a problem into `folder` and return its file.
        fn import(&self, folder: &str, name: &str) -> PathBuf {
            let mut problem = problem(&["1"]);
            problem.name = name.into();
            problem.url = url(name);
            self.ops
                .import_problem(problem, &self.folder(folder))
                .unwrap()
                .problem
                .code_file
        }

        fn edit(&self, file: &Path, inputs: &[&str]) {
            let mut edited = self.entry(file).unwrap().problem;
            edited.test_cases = cases(inputs);
            self.ops.save_cases(&edited).unwrap();
        }

        fn entry(&self, file: &Path) -> Option<Entry> {
            self.ops.load_entry(&Location::of(file))
        }

        fn inputs(&self, file: &Path) -> Vec<String> {
            let entry = self.entry(file).expect("an entry");
            let cases = entry.problem.test_cases.into_iter();
            cases.map(|case| case.input).collect()
        }

        fn rename(&self, from: &str, to: &str) {
            let cp = self.root.join("cp");
            fs::rename(cp.join(from), cp.join(to)).unwrap();
        }

        fn sync(&self) -> SyncReport {
            sync(&self.ops, &self.root.join("cp")).unwrap()
        }

        fn counts(&self) -> (usize, usize, usize) {
            let report = self.sync();
            (report.linked, report.fine, report.skipped.len())
        }
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn url(name: &str) -> String {
        format!("https://codeforces.com/contest/1/problem/{name}")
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

    fn problem(inputs: &[&str]) -> ActiveProblem {
        ActiveProblem {
            name: "A".into(),
            url: url("A"),
            time_limit: 1000,
            test_cases: cases(inputs),
            original: None,
            code_file: PathBuf::new(),
            checker: None,
        }
    }

    #[test]
    fn a_moved_folder_gets_its_edited_cases_back() {
        let setup = Setup::new("move");
        let file = setup.import("round1", "A");
        setup.edit(&file, &["1", "mine"]);
        let old = setup.entry(&file).unwrap().path;
        setup.rename("round1", "round2");
        let moved = setup.root.join("cp/round2/A.cpp");

        assert_eq!(setup.counts(), (1, 0, 0));
        assert_eq!(setup.inputs(&moved), ["1", "mine"]);
        assert!(!old.exists(), "the old entry was removed");
        assert_eq!(setup.counts(), (0, 1, 0), "a second sync has nothing to do");
    }

    #[test]
    fn an_unedited_entry_gives_way_to_the_users_cases() {
        let setup = Setup::new("replace_unedited");
        let file = setup.import("round1", "A");
        setup.edit(&file, &["1", "mine"]);
        setup.rename("round1", "round2");
        // Opened before the sync: that made an entry from the originals.
        let moved = setup.root.join("cp/round2/A.cpp");
        setup.ops.open_cases(&moved);
        assert_eq!(setup.inputs(&moved), ["1"]);
        let mut entry = setup.entry(&moved).unwrap().problem;
        entry.checker = Some(Checker::Lines);
        setup.ops.save_cases(&entry).unwrap();

        assert_eq!(setup.counts(), (1, 0, 0));
        assert_eq!(setup.inputs(&moved), ["1", "mine"]);
        assert_eq!(
            setup.entry(&moved).unwrap().problem.checker,
            Some(Checker::Lines),
            "a checker set here is kept"
        );
    }

    #[test]
    fn edited_cases_are_never_replaced() {
        let setup = Setup::new("edited");
        let file = setup.import("round1", "A");
        setup.edit(&file, &["1", "old"]);
        let lost = setup.entry(&file).unwrap().path;
        setup.rename("round1", "round2");
        let moved = setup.root.join("cp/round2/A.cpp");
        setup.ops.open_cases(&moved);
        setup.edit(&moved, &["1", "new"]);
        assert_eq!(setup.counts(), (0, 1, 0));
        assert_eq!(setup.inputs(&moved), ["1", "new"]);
        assert!(lost.exists());

        // Unknown originals count as edited.
        let mut unknown = setup.entry(&moved).unwrap().problem;
        unknown.original = None;
        setup.ops.save_cases(&unknown).unwrap();
        assert_eq!(setup.counts(), (0, 1, 0));
        assert_eq!(setup.inputs(&moved), ["1", "new"]);
    }

    #[test]
    fn several_lost_copies_are_linked_only_when_they_agree() {
        let setup = Setup::new("several");
        for (folder, input) in [("one", "x"), ("two", "y")] {
            let file = setup.import(folder, "A");
            setup.edit(&file, &["1", input]);
            fs::remove_dir_all(file.parent().unwrap()).unwrap();
        }
        let file = setup.folder("three").join("A.cpp");
        // Another link to the same problem.
        fs::write(&file, format!("// URL: {}/\n", url("A").to_lowercase())).unwrap();

        let report = setup.sync();
        assert_eq!((report.linked, report.fine), (0, 0));
        assert_eq!(
            report.skipped,
            [(
                file.clone(),
                "2 saved copies with different cases".to_string()
            )]
        );
        assert!(setup.entry(&file).is_none());
        assert_eq!(setup.ops.all_entries().len(), 2);

        // Once both hold the same cases, either will do.
        for mut entry in setup.ops.all_entries() {
            entry.problem.test_cases = cases(&["1", "x"]);
            fs::write(&entry.path, serde_json::to_string(&entry.problem).unwrap()).unwrap();
        }
        assert_eq!(setup.counts(), (1, 0, 0));
        assert_eq!(setup.inputs(&file), ["1", "x"]);
        assert_eq!(setup.counts(), (0, 1, 0));
    }

    #[test]
    fn a_copy_of_a_live_folder_gets_the_originals() {
        let setup = Setup::new("live");
        let file = setup.import("round1", "A");
        setup.edit(&file, &["1", "mine"]);
        let copy = setup.folder("round2").join("A.cpp");
        fs::copy(&file, &copy).unwrap();
        assert_eq!(setup.counts(), (1, 1, 0));
        assert_eq!(setup.inputs(&copy), ["1"]);
        assert_eq!(setup.inputs(&file), ["1", "mine"]);
    }

    #[test]
    fn old_format_files_are_converted_and_kept() {
        let setup = Setup::new("old");
        let old = setup.ops.tc_dir.join("A.json");
        fs::write(
            &old,
            serde_json::to_string(&problem(&["1", "mine"])).unwrap(),
        )
        .unwrap();
        // One with the header, one that never had a header.
        let with = setup.folder("one").join("A.cpp");
        fs::write(&with, format!("// URL: {}\n", url("A"))).unwrap();
        let without = setup.folder("two").join("A.py");
        fs::write(&without, "print()\n").unwrap();
        // Same name, other problem.
        let other = setup.folder("three").join("A.cpp");
        fs::write(&other, format!("// URL: {}\n", url("Z"))).unwrap();

        let report = setup.sync();
        assert_eq!((report.linked, report.fine), (2, 0));
        assert_eq!(
            report.skipped,
            [(other, "no saved cases for its URL".to_string())]
        );
        assert_eq!(setup.inputs(&with), ["1", "mine"]);
        assert_eq!(setup.inputs(&without), ["1", "mine"]);
        assert!(old.exists());
    }

    #[test]
    fn the_walk_skips_hidden_build_and_symlinked_folders() {
        let setup = Setup::new("walk");
        let outside = setup.root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("A.cpp"), "").unwrap();
        for folder in [".git", "Library", "node_modules", "target", "deep/er"] {
            fs::write(setup.folder(folder).join("A.cpp"), "").unwrap();
        }
        fs::write(setup.folder("deep").join("notes.txt"), "").unwrap();
        fs::write(setup.folder("deep").join("._A.cpp"), "").unwrap();
        std::os::unix::fs::symlink(&outside, setup.root.join("cp/link")).unwrap();

        let report = setup.sync();
        assert_eq!(
            report.skipped,
            [(setup.root.join("cp/deep/er/A.cpp"), "no URL".to_string())]
        );
        assert_eq!(
            report.to_string(),
            format!(
                "linked 0 · already fine 0 · skipped 1\n  {} — no URL",
                setup.root.join("cp/deep/er/A.cpp").display()
            )
        );
    }

    #[test]
    fn a_folder_left_as_a_symlink_or_renamed_in_case_counts_as_moved() {
        let setup = Setup::new("alias");
        let file = setup.import("round1", "A");
        setup.edit(&file, &["1", "mine"]);
        setup.rename("round1", "round2");
        let cp = setup.root.join("cp");
        std::os::unix::fs::symlink(cp.join("round2"), cp.join("round1")).unwrap();
        assert_eq!(setup.counts(), (1, 0, 0));
        assert_eq!(setup.inputs(&cp.join("round2/A.cpp")), ["1", "mine"]);

        setup.rename("round2", "Round2");
        assert_eq!(setup.counts(), (1, 0, 0));
        assert_eq!(setup.inputs(&cp.join("Round2/A.cpp")), ["1", "mine"]);
    }

    #[test]
    fn unreadable_saved_files_are_reported_not_fatal() {
        let setup = Setup::new("corrupt");
        let file = setup.import("round1", "A");
        let path = setup.entry(&file).unwrap().path;
        fs::write(&path, "{ oops").unwrap();
        fs::write(setup.ops.tc_dir.join("junk.json"), b"\xff").unwrap();
        fs::create_dir(setup.ops.tc_dir.join("folder.json")).unwrap();
        let report = setup.sync();
        assert_eq!(
            report.skipped,
            [(
                setup.root.join("cp/round1/A.cpp"),
                "its saved cases cannot be read".to_string()
            )]
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ oops");
    }

    #[test]
    fn a_bad_folder_is_an_error() {
        let setup = Setup::new("bad");
        assert!(sync(&setup.ops, &setup.root.join("nope")).is_err());
        let file = setup.import("round1", "A");
        assert!(sync(&setup.ops, &file).is_err());
    }
}

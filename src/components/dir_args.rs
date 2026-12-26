//! How the directory console reads its command line: words, quotes and `\ `
//! as in a shell, and the way back, a path written so that it reads as one.

/// One word of the line, with its quotes and backslashes taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// Where it stands in the line, in bytes, quotes included.
    pub start: usize,
    pub end: usize,
    /// Written with quotes or a backslash.
    pub quoted: bool,
    /// Its first character is a plain one, so `~` and `-` mean something.
    bare_start: bool,
}

impl Word {
    pub fn is_option(&self) -> bool {
        self.bare_start && self.text.len() > 1 && self.text.starts_with('-')
    }

    pub fn path(&self) -> PathArg {
        PathArg {
            text: self.text.clone(),
            home: self.bare_start && (self.text == "~" || self.text.starts_with("~/")),
        }
    }
}

/// Splits `line` into words. The second value is the quote, or the `\` at
/// the very end, that was never finished.
pub fn split_words(line: &str) -> (Vec<Word>, Option<char>) {
    let mut words = Vec::new();
    let mut word: Option<Word> = None;
    let mut open = None;
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if open.is_none() && c.is_whitespace() {
            words.extend(word.take().map(|word| Word { end: at, ..word }));
            continue;
        }
        let word = word.get_or_insert_with(|| Word {
            text: String::new(),
            start: at,
            end: line.len(),
            quoted: false,
            bare_start: !matches!(c, '"' | '\'' | '\\'),
        });
        match (open, c) {
            (Some(quote), c) if c == quote => open = None,
            (None, '"' | '\'') => {
                open = Some(c);
                word.quoted = true;
            }
            (None, '\\') => {
                word.quoted = true;
                match chars.next() {
                    Some((_, next)) => word.text.push(next),
                    None => open = Some(c),
                }
            }
            (Some('"'), '\\') => match chars.next_if(|(_, next)| "\"\\$`".contains(*next)) {
                Some((_, next)) => word.text.push(next),
                None => word.text.push(c),
            },
            _ => word.text.push(c),
        }
    }
    words.extend(word);
    (words, open)
}

/// A path as the console understood it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathArg {
    pub text: String,
    /// The leading `~` is the home folder, not a folder of that name.
    pub home: bool,
}

impl PathArg {
    /// `name` inside this folder; `self` is empty or ends in `/`.
    pub fn with(&self, name: &str) -> Self {
        Self {
            text: format!("{}{name}", self.text),
            home: self.home,
        }
    }

    /// The way to type it: [`split_words`] reads it back as this one path.
    pub fn typed(&self) -> String {
        let mut typed = String::new();
        if self.text.starts_with('-') {
            typed.push_str("./");
        } else if self.text.starts_with('~') && !self.home {
            typed.push('\\');
        }
        for c in self.text.chars() {
            if c.is_whitespace() || matches!(c, '"' | '\'' | '\\') {
                typed.push('\\');
            }
            typed.push(c);
        }
        typed
    }
}

/// The options of `ls`, which stand before or after its folder, and the
/// words of that folder.
pub fn split_options(args: &[Word]) -> (Vec<&Word>, &[Word]) {
    let front = args.iter().take_while(|word| word.is_option()).count();
    let (before, rest) = args.split_at(front);
    let after = rest.iter().rev().take_while(|word| word.is_option());
    let (path, after) = rest.split_at(rest.len() - after.count());
    (before.iter().chain(after).collect(), path)
}

/// `words`, which follow each other in `line`, as one path: several of them
/// are one name with spaces.
pub fn joined(line: &str, words: &[Word]) -> PathArg {
    let Some(first) = words.first() else {
        return PathArg::default();
    };
    let mut path = first.path();
    for pair in words.windows(2) {
        path.text.push_str(&line[pair[0].end..pair[1].start]);
        path.text.push_str(&pair[1].text);
    }
    path
}

/// The path argument being typed.
pub struct PathSlot {
    /// Everything before it: `cd `, `rm -r a.cpp `.
    pub head: String,
    /// What there is of it.
    pub typed: PathArg,
    /// The cursor is in it. It is not in `cd` or `ls -a`, which still need
    /// a space.
    pub begun: bool,
    pub with_files: bool,
}

/// Where a path goes in `line`; `None` when its command takes none.
pub fn path_slot(line: &str) -> Option<PathSlot> {
    let (words, _) = split_words(line);
    let (command, args) = words.split_first()?;
    let last_end = words.last()?.end;
    let spaced = last_end < line.len();
    let with_files = command.text == "rm";
    let new = |head: &str, begun| PathSlot {
        head: format!("{}{}", head, if begun { "" } else { " " }),
        typed: PathArg::default(),
        begun,
        with_files,
    };
    match command.text.as_str() {
        "rm" => Some(match args.last() {
            Some(word) if !spaced && !word.is_option() => PathSlot {
                head: line[..word.start].to_string(),
                typed: word.path(),
                begun: true,
                with_files,
            },
            _ => new(line, spaced),
        }),
        "cd" | "mkdir" | "ls" => {
            let (options, path) = if command.text == "ls" {
                split_options(args)
            } else {
                (Vec::new(), args)
            };
            let (Some(first), Some(last)) = (path.first(), path.last()) else {
                return Some(new(line, spaced));
            };
            // An option after the folder moves in front of it.
            let mut head = line[..first.start].to_string();
            let after = options.iter().filter(|option| option.start > first.start);
            let mut begun = true;
            for option in after {
                head.push_str(&option.text);
                head.push(' ');
                begun = false;
            }
            let mut typed = joined(line, path);
            if begun {
                typed.text.push_str(&line[last.end..]);
            }
            Some(PathSlot {
                head,
                typed,
                begun,
                with_files,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(line: &str) -> Vec<String> {
        let (words, open) = split_words(line);
        assert_eq!(open, None, "{line}");
        words.into_iter().map(|word| word.text).collect()
    }

    #[test]
    fn words_split_like_a_shell() {
        assert_eq!(texts("  rm  -r a  b "), ["rm", "-r", "a", "b"]);
        assert_eq!(texts(r#"rm "My Folder" b"#), ["rm", "My Folder", "b"]);
        assert_eq!(texts("rm 'My Folder' b"), ["rm", "My Folder", "b"]);
        assert_eq!(texts(r"rm My\ Folder b"), ["rm", "My Folder", "b"]);
        assert_eq!(texts(r#"rm My" "Fol'd'er"#), ["rm", "My Folder"]);
        assert_eq!(texts(r#""a \"b\" \n" '\'"#), [r#"a "b" \n"#, r"\"]);
        assert_eq!(texts(r#"rm """#), ["rm", ""]);

        assert_eq!(split_words(r#"rm "My Fol"#).1, Some('"'));
        assert_eq!(split_words("rm Tom's").1, Some('\''));
        assert_eq!(split_words(r"rm My\").1, Some('\\'));
    }

    #[test]
    fn only_a_plain_tilde_or_dash_is_special() {
        let word = |line: &str| split_words(line).0.remove(0);
        assert!(word("~").path().home && word("~/cp").path().home);
        for line in [r"\~", "'~'", "~cp", r#""~/cp""#] {
            assert!(!word(line).path().home, "{line}");
        }
        assert!(word("-r").is_option());
        assert!(!word("-").is_option() && !word("'-r'").is_option());
    }

    #[test]
    fn a_typed_path_reads_back_as_itself() {
        for text in ["cp/", "My Folder/", r#"it's a "b\c""#, "~", "~/x", "a  b"] {
            let path = PathArg {
                text: text.to_string(),
                home: false,
            };
            let typed = path.typed();
            let (words, open) = split_words(&typed);
            assert_eq!((words.len(), open), (1, None), "{typed}");
            assert_eq!(words[0].path(), path, "{typed}");
        }
        let home = PathArg {
            text: "~/My Folder/".to_string(),
            home: true,
        };
        assert_eq!(home.typed(), r"~/My\ Folder/");
        let dash = PathArg::default().with("-r");
        assert_eq!(dash.typed(), "./-r", "never an option");
    }

    #[test]
    fn the_path_being_typed_is_found() {
        let slot = |line: &str| {
            let slot = path_slot(line).expect(line);
            (slot.head, slot.typed.text, slot.begun)
        };
        let wanted = |head: &str, typed: &str, begun| (head.to_string(), typed.to_string(), begun);
        assert_eq!(slot("cd"), wanted("cd ", "", false));
        assert_eq!(slot("cd My Fo"), wanted("cd ", "My Fo", true));
        assert_eq!(slot(r"cd My\ "), wanted("cd ", "My ", true));
        assert_eq!(slot("ls -a"), wanted("ls -a ", "", false));
        assert_eq!(slot("ls -a cp/"), wanted("ls -a ", "cp/", true));
        assert_eq!(slot("ls cp -a"), wanted("ls -a ", "cp", false));
        assert_eq!(slot("rm -r a ro"), wanted("rm -r a ", "ro", true));
        assert_eq!(slot("rm -r a "), wanted("rm -r a ", "", true));
        assert_eq!(slot("rm -r"), wanted("rm -r ", "", false));
        assert_eq!(slot(r#"rm a "My Fo"#), wanted("rm a ", "My Fo", true));
        assert!(path_slot("pwd ").is_none() && path_slot("").is_none());
    }
}

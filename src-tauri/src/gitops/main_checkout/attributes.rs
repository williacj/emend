// ABOUTME: Whether Git's attributes put an external filter on a path, as the working tree gives them
// ABOUTME: and as a commit gives them (§3.2c (5)). Follows Git's own rules, which libgit2's do not.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use git2::{ConfigLevel, Index, Repository};

use super::scope::NameRules;
use super::{Blob, CheckpointError};

const FILE: &str = ".gitattributes";
const MACRO_PREFIX: &[u8] = b"[attr]";
const FILTER: &[u8] = b"filter";
const MAX_LINE: usize = 2048;
const MAX_FILE: usize = 100 * 1024 * 1024;
/// How many partly read ways of taking a commit's spellings are remembered, so that none is read
/// twice. It bounds that memory and never changes an answer.
const MAX_REMEMBERED: usize = 1 << 16;
/// The macro Git defines itself, which any file's definition replaces.
const BUILT_IN: &[u8] = b"[attr]binary -diff -merge -text";

/// Git's blank characters.
fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    Set,
    Unset,
    Unspecified,
    Value,
}

type Assignments = Vec<(Vec<u8>, State)>;

enum Line {
    Macro(Vec<u8>, Assignments),
    Pattern(Vec<u8>, Assignments),
}

/// One attributes file's lines.
#[derive(Default)]
struct Source(Vec<Line>);

// Git reads a file on disk line by line and a blob as one C string, and what each makes of the
// same bytes differs.
impl Source {
    /// A file on disk, or `None` where it is too large for Git to read.
    fn from_file(bytes: &[u8]) -> Option<Source> {
        // Git measures the file before it strips the byte-order mark.
        if bytes.len() >= MAX_FILE {
            return None;
        }
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let lines = bytes.split_inclusive(|&byte| byte == b'\n').map(|line| {
            let line = line
                .strip_suffix(b"\r\n")
                .or_else(|| line.strip_suffix(b"\n"))
                .unwrap_or(line);
            // A NUL ends its line.
            before_nul(line)
        });
        Some(Source::from_lines(lines))
    }

    /// A blob of the index or of a commit, which keeps its byte-order mark and each line's CR.
    fn from_blob(bytes: &[u8]) -> Source {
        // Git ignores a larger blob whole.
        if bytes.len() >= MAX_FILE {
            return Source::default();
        }
        // A NUL ends the whole blob.
        let lines = before_nul(bytes).split(|&byte| byte == b'\n');
        Source::from_lines(lines)
    }

    fn from_lines<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Source {
        Source(
            lines
                // Git ignores a longer line, and the limit bounds how deep a pattern recurses.
                .filter(|line| line.len() < MAX_LINE)
                .filter_map(parse_line)
                .collect(),
        )
    }

    /// What the lines that match `path` assign, the last line first.
    fn matched(&self, path: &str, ignores_case: bool) -> Vec<&Assignments> {
        self.0
            .iter()
            .rev()
            .filter_map(|line| match line {
                Line::Pattern(pattern, assigned)
                    if matches_path(pattern, path.as_bytes(), ignores_case) =>
                {
                    Some(assigned)
                }
                _ => None,
            })
            .collect()
    }
}

fn before_nul(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&byte| byte == 0);
    &bytes[..end.unwrap_or(bytes.len())]
}

/// A line of an attributes file, or `None` where Git takes nothing from it.
fn parse_line(line: &[u8]) -> Option<Line> {
    let start = line.iter().position(|&byte| !is_blank(byte))?;
    let line = &line[start..];
    if line[0] == b'#' {
        return None;
    }
    let quoted = (line[0] == b'"').then(|| unquote(line)).flatten();
    let (name, rest) = quoted.unwrap_or_else(|| {
        let (name, rest) = first_word(line);
        (name.to_vec(), rest)
    });
    // Git measures a quoted name as decoded, and then reads it only up to a NUL.
    let decoded = name.len();
    let name = before_nul(&name);
    // A quoted line may define a macro too, and `[attr]` on its own is a pattern.
    if decoded > MACRO_PREFIX.len() {
        if let Some(definition) = name.strip_prefix(MACRO_PREFIX) {
            let (name, _) = first_word(definition);
            return is_attribute_name(name)
                .then(|| assignments(rest))
                .flatten()
                .map(|assigned| Line::Macro(name.to_vec(), assigned));
        }
    }
    // Git ignores a negative pattern, and one that only a folder can match.
    if name.starts_with(b"!") || name.ends_with(b"/") {
        return None;
    }
    Some(Line::Pattern(name.to_vec(), assignments(rest)?))
}

/// The first blank-delimited word of `text`, and what follows it.
fn first_word(text: &[u8]) -> (&[u8], &[u8]) {
    let start = text
        .iter()
        .position(|&byte| !is_blank(byte))
        .unwrap_or(text.len());
    let text = &text[start..];
    let end = text
        .iter()
        .position(|&byte| is_blank(byte))
        .unwrap_or(text.len());
    text.split_at(end)
}

/// The C-quoted string `line` opens with, and what follows it, or `None` if it is not one.
fn unquote(line: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut text = Vec::new();
    let mut at = 1;
    loop {
        match *line.get(at)? {
            b'"' => return Some((text, &line[at + 1..])),
            b'\\' => {
                at += 1;
                text.push(match *line.get(at)? {
                    b'a' => 7,
                    b'b' => 8,
                    b'f' => 12,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'v' => 11,
                    byte @ (b'\\' | b'"') => byte,
                    first @ b'0'..=b'3' => {
                        let mut value = first - b'0';
                        for _ in 0..2 {
                            at += 1;
                            let digit @ b'0'..=b'7' = *line.get(at)? else {
                                return None;
                            };
                            value = value * 8 + (digit - b'0');
                        }
                        value
                    }
                    _ => return None,
                });
            }
            byte => text.push(byte),
        }
        at += 1;
    }
}

fn is_attribute_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name[0] != b'-'
        // Git keeps these names for itself.
        && !name.starts_with(b"builtin_")
        && name
            .iter()
            .all(|&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

/// The attributes a line assigns. One bad name makes Git drop the whole line.
fn assignments(mut rest: &[u8]) -> Option<Assignments> {
    let mut found = Vec::new();
    loop {
        let (word, after) = first_word(rest);
        if word.is_empty() {
            return Some(found);
        }
        rest = after;
        // A name ends at `=`, after `-` and `!` too, where the value counts for nothing.
        let equals = word.iter().position(|&byte| byte == b'=');
        let name = &word[..equals.unwrap_or(word.len())];
        let (name, state) = match word[0] {
            b'-' => (&name[1..], State::Unset),
            b'!' => (&name[1..], State::Unspecified),
            _ if equals.is_some() => (name, State::Value),
            _ => (name, State::Set),
        };
        if !is_attribute_name(name) {
            return None;
        }
        found.push((name.to_vec(), state));
    }
}

/// The attribute files that bind a checkout, apart from the `.gitattributes` inside it.
pub(super) struct Attributes<'a> {
    workdir: &'a Path,
    index: &'a Index,
    repo: &'a Repository,
    rules: NameRules,
    /// The system's file and the user's, which rank below every file in the checkout.
    outside: Vec<Source>,
    /// `info/attributes`, which ranks above them all.
    info: Source,
    /// The commit's `.gitattributes` files, by the identity of their path. A commit can hold two
    /// spellings of one.
    committed: BTreeMap<String, Vec<Vec<u8>>>,
    /// The `.gitattributes` of each folder read so far.
    folders: HashMap<String, FolderSources>,
}

/// One folder's `.gitattributes`, as the working tree has it and as the commit does.
struct FolderSources {
    working: Source,
    /// Never empty.
    committed: Vec<Source>,
}

impl<'a> Attributes<'a> {
    pub fn load(
        repo: &'a Repository,
        workdir: &'a Path,
        index: &'a Index,
        commit: &BTreeMap<String, Blob>,
        rules: NameRules,
    ) -> Result<Attributes<'a>, CheckpointError> {
        let mut outside = vec![Source::from_blob(BUILT_IN)];
        for file in outside_files(repo, workdir)? {
            outside.extend(read_attributes(&file)?.and_then(|bytes| Source::from_file(&bytes)));
        }
        let info = read_attributes(&repo.commondir().join("info").join("attributes"))?;
        let mut committed: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
        for (path, blob) in commit {
            let identity = rules.identity(path);
            if identity.rsplit('/').next() == Some(FILE) {
                let content = repo.find_blob(blob.id)?.content().to_vec();
                let same = committed.entry(identity.into_owned());
                same.or_default().push(content);
            }
        }
        Ok(Attributes {
            workdir,
            index,
            repo,
            rules,
            outside,
            info: info
                .and_then(|bytes| Source::from_file(&bytes))
                .unwrap_or_default(),
            committed,
            folders: HashMap::new(),
        })
    }

    /// Whether the attributes give `path`, relative to the working directory, a `filter` value,
    /// either as the working tree has them or as the commit does.
    pub fn filters(&mut self, path: &str) -> Result<bool, CheckpointError> {
        // The working directory, then each folder down to the path's own.
        let folders: Vec<&str> = std::iter::once("")
            .chain(path.match_indices('/').map(|(end, _)| &path[..end]))
            .collect();
        for folder in &folders {
            if !self.folders.contains_key(*folder) {
                let sources = self.read_folder(folder)?;
                self.folders.insert((*folder).to_string(), sources);
            }
        }
        let read: Vec<&FolderSources> = folders
            .iter()
            .map(|folder| &self.folders[*folder])
            .collect();
        let working = read.iter().map(|folder| vec![&folder.working]).collect();
        if self.gives_filter(path, &folders, working) {
            return Ok(true);
        }
        // The root's file may define macros, so each of the commit's is read on its own.
        Ok(read[0].committed.iter().any(|root| {
            let deeper = read[1..]
                .iter()
                .map(|folder| folder.committed.iter().collect());
            let committed = std::iter::once(vec![root]).chain(deeper).collect();
            self.gives_filter(path, &folders, committed)
        }))
    }

    /// Whether `path` gets a `filter` value where each of `folders`, from the working directory
    /// down, has one of the files `choices` gives it.
    fn gives_filter(&self, path: &str, folders: &[&str], choices: Vec<Vec<&Source>>) -> bool {
        // Lowest rank first.
        let outside = self.outside.iter().map(|source| Level::of(source, path));
        let mut levels: Vec<Level> = outside.collect();
        levels.extend(folders.iter().zip(choices).map(|(folder, sources)| Level {
            sources,
            below: path[folder.len()..].trim_start_matches('/'),
        }));
        levels.push(Level::of(&self.info, path));
        gives_filter_a_value(&levels, path, self.rules.ignores_case)
    }

    fn read_folder(&self, folder: &str) -> Result<FolderSources, CheckpointError> {
        let file = match folder {
            "" => FILE.to_string(),
            folder => format!("{folder}/{FILE}"),
        };
        // Git takes the index's copy of a file that the working tree does not have, has too large
        // to read, or has as a symbolic link, which Git does not follow.
        let on_disk = self.workdir.join(&file);
        let linked = fs::symlink_metadata(&on_disk).is_ok_and(|found| found.is_symlink());
        let content = if linked {
            None
        } else {
            read_attributes(&on_disk)?
        };
        let working = match content.and_then(|bytes| Source::from_file(&bytes)) {
            Some(source) => source,
            None => match self.index.get_path(Path::new(&file), 0) {
                Some(entry) => Source::from_blob(self.repo.find_blob(entry.id)?.content()),
                None => Source::default(),
            },
        };
        let committed = match self.committed.get(self.rules.identity(&file).as_ref()) {
            Some(files) => files.iter().map(|bytes| Source::from_blob(bytes)).collect(),
            None => vec![Source::default()],
        };
        Ok(FolderSources { working, committed })
    }
}

/// The system's attributes file and the user's, in rank order.
fn outside_files(repo: &Repository, workdir: &Path) -> Result<Vec<PathBuf>, CheckpointError> {
    let search = |level| -> Result<Vec<PathBuf>, git2::Error> {
        // SAFETY: reading a search path races only with setting one, which Emend never does.
        let paths = unsafe { git2::opts::get_search_path(level) }?;
        Ok(std::env::split_paths(&*paths.to_string_lossy()).collect())
    };
    let mut files: Vec<PathBuf> = search(ConfigLevel::System)?
        .into_iter()
        .map(|folder| folder.join("gitattributes"))
        .collect();
    match repo.config()?.get_path("core.attributesfile") {
        // A relative path is relative to the working directory, where Git runs.
        Ok(file) => files.push(workdir.join(file)),
        Err(error) if error.code() == git2::ErrorCode::NotFound => files.extend(
            search(ConfigLevel::XDG)?
                .into_iter()
                .map(|folder| folder.join("attributes")),
        ),
        Err(error) => return Err(error.into()),
    }
    Ok(files)
}

fn read_attributes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The files that may stand at one rank, and the part of the path their patterns match against.
struct Level<'a> {
    sources: Vec<&'a Source>,
    below: &'a str,
}

impl<'a> Level<'a> {
    fn of(source: &'a Source, below: &'a str) -> Level<'a> {
        Level {
            sources: vec![source],
            below,
        }
    }
}

type Macros<'a> = HashMap<&'a [u8], &'a Assignments>;

/// Whether any way of taking one file at each level gives `filter` a value. Resolves as Git does:
/// from the highest rank down, the first assignment of each attribute stands, and a macro that is
/// set assigns its own attributes in its place.
///
/// The ways are never listed, as their number is the product of the levels' choices. They are
/// followed one at a time, and those that have assigned the same names that can still change
/// `filter` are one way from there down. Where lines set many macros that lead to `filter`, and
/// two spellings assign them differently, the time this takes can still double with each level.
/// Stopping short would mean answering without knowing.
fn gives_filter_a_value(levels: &[Level], path: &str, ignores_case: bool) -> bool {
    let mut macros = Macros::new();
    // A file below the working directory's own may not define a macro. Its patterns match against
    // less than the whole path.
    for level in levels.iter().filter(|level| level.below == path) {
        for line in level.sources.iter().flat_map(|source| &source.0) {
            if let Line::Macro(name, assigned) = line {
                macros.insert(name, assigned);
            }
        }
    }
    // What the lines that match the path assign, for each file of each level.
    let matched: Vec<Vec<Vec<&Assignments>>> = levels
        .iter()
        .map(|level| {
            let sources = level.sources.iter();
            sources
                .map(|source| source.matched(level.below, ignores_case))
                .collect()
        })
        .collect();
    // A macro that no line sets never expands, so which ways have assigned it changes nothing.
    let mut bearing = bearing_on_filter(&macros);
    let settable = settable(matched.iter().flatten().flatten().copied(), &macros);
    bearing.retain(|name| settable.contains(name));
    // The ways still to follow: how many levels each has yet to read, and the bearing names it
    // has assigned. All of them leave `filter` open.
    let mut pending = vec![(matched.len(), BTreeSet::new())];
    let mut remembered = HashSet::new();
    while let Some((unread, known)) = pending.pop() {
        let Some(below) = unread.checked_sub(1) else {
            continue;
        };
        for lines in &matched[below] {
            let mut known = known.clone();
            let mut filter = None;
            for assigned in lines {
                assign(assigned, &macros, &bearing, &mut known, &mut filter);
            }
            match filter {
                Some(State::Value) => return true,
                Some(_) => {}
                None => {
                    let way = (below, known);
                    if !remembered.contains(&way) {
                        if remembered.len() < MAX_REMEMBERED {
                            remembered.insert(way.clone());
                        }
                        pending.push(way);
                    }
                }
            }
        }
    }
    false
}

/// The names that some line among `matched` sets, itself or through the macros it sets.
fn settable<'a>(
    matched: impl Iterator<Item = &'a Assignments>,
    macros: &Macros<'a>,
) -> HashSet<&'a [u8]> {
    let mut found = HashSet::new();
    let mut pending: Vec<&Assignments> = matched.collect();
    while let Some(assigned) = pending.pop() {
        for (name, state) in assigned {
            if *state == State::Set && found.insert(name.as_slice()) {
                pending.extend(macros.get(name.as_slice()).copied());
            }
        }
    }
    found
}

/// `filter`, and each macro that assigns it or another such name. No other name can change what
/// `filter` comes to.
fn bearing_on_filter<'a>(macros: &Macros<'a>) -> BTreeSet<&'a [u8]> {
    let mut bearing = BTreeSet::from([FILTER]);
    loop {
        let found = bearing.len();
        for (&name, assigned) in macros {
            if assigned
                .iter()
                .any(|(other, _)| bearing.contains(other.as_slice()))
            {
                bearing.insert(name);
            }
        }
        if bearing.len() == found {
            return bearing;
        }
    }
}

fn assign<'a>(
    assigned: &'a Assignments,
    macros: &Macros<'a>,
    bearing: &BTreeSet<&[u8]>,
    known: &mut BTreeSet<&'a [u8]>,
    filter: &mut Option<&'a State>,
) {
    for (name, state) in assigned.iter().rev() {
        let name = name.as_slice();
        if name == FILTER {
            filter.get_or_insert(state);
        } else if bearing.contains(name) && known.insert(name) && *state == State::Set {
            if let Some(expansion) = macros.get(name) {
                assign(expansion, macros, bearing, known, filter);
            }
        }
    }
}

/// Whether `pattern` matches `path`, which is relative to the folder of the pattern's file.
fn matches_path(pattern: &[u8], path: &[u8], ignores_case: bool) -> bool {
    let (pattern, path) = if pattern.contains(&b'/') {
        (pattern.strip_prefix(b"/").unwrap_or(pattern), path)
    } else {
        let name = path.rsplit(|&byte| byte == b'/').next().unwrap_or(path);
        (pattern, name)
    };
    Glob {
        pattern,
        text: path,
        ignores_case,
        failed: HashSet::new(),
    }
    .matches(0, 0)
}

/// Git's `wildmatch`, where only `**` between slashes crosses one.
struct Glob<'a> {
    pattern: &'a [u8],
    text: &'a [u8],
    ignores_case: bool,
    /// Where matching has already failed, which bounds the backtracking.
    failed: HashSet<(usize, usize)>,
}

impl Glob<'_> {
    fn matches(&mut self, at: usize, from: usize) -> bool {
        if self.failed.contains(&(at, from)) {
            return false;
        }
        let matched = self.step(at, from);
        if !matched {
            self.failed.insert((at, from));
        }
        matched
    }

    fn step(&mut self, mut at: usize, from: usize) -> bool {
        // Git lowercases the path's byte and a plain byte of the pattern, but not an escaped one
        // or one inside a class.
        let ignores_case = self.ignores_case;
        let fold = |byte: u8| {
            if ignores_case {
                byte.to_ascii_lowercase()
            } else {
                byte
            }
        };
        let next = self.text.get(from).copied().map(fold);
        let Some(&token) = self.pattern.get(at) else {
            return next.is_none();
        };
        match token {
            b'*' => {
                let first = at;
                while self.pattern.get(at) == Some(&b'*') {
                    at += 1;
                }
                let after = &self.pattern[at..];
                let crosses = at - first > 1
                    && (first == 0 || self.pattern[first - 1] == b'/')
                    && (after.is_empty() || after.starts_with(b"/") || after.starts_with(b"\\/"));
                // `**/` also matches no folder at all, which `**\/` does not.
                if crosses && after.starts_with(b"/") && self.matches(at + 1, from) {
                    return true;
                }
                // The stars take one more byte each time round. Only their first position may
                // match no folder, so `**/b` does not match `db`.
                let mut end = from;
                loop {
                    if self.matches(at, end) {
                        return true;
                    }
                    match self.text.get(end) {
                        Some(&byte) if crosses || byte != b'/' => end += 1,
                        _ => return false,
                    }
                }
            }
            b'?' => next.is_some_and(|byte| byte != b'/') && self.matches(at + 1, from + 1),
            b'[' => next.is_some_and(|byte| {
                self.class(at + 1, byte)
                    .is_some_and(|end| byte != b'/' && self.matches(end, from + 1))
            }),
            _ => {
                let literal = match token {
                    b'\\' => {
                        at += 1;
                        self.pattern.get(at).copied()
                    }
                    token => Some(fold(token)),
                };
                next.zip(literal)
                    .is_some_and(|(byte, literal)| byte == literal)
                    && self.matches(at + 1, from + 1)
            }
        }
    }

    /// Where the pattern goes on after the class that starts at `at`, if `byte` is in it.
    fn class(&self, mut at: usize, byte: u8) -> Option<usize> {
        let pattern = self.pattern;
        let negated = matches!(pattern.get(at), Some(b'!' | b'^'));
        at += usize::from(negated);
        // The other form that a range or `[:upper:]` also takes where case is ignored.
        let upper =
            (self.ignores_case && byte.is_ascii_lowercase()).then(|| byte.to_ascii_uppercase());
        let mut found = false;
        let mut first = true;
        // The character a `-` would start a range from. It is itself in the class, even where
        // the range is empty.
        let mut previous = None;
        loop {
            let mut current = *pattern.get(at)?;
            if current == b']' && !first {
                return (found != negated).then_some(at + 1);
            }
            first = false;
            if current == b'-' && pattern.get(at + 1).is_some_and(|&byte| byte != b']') {
                if let Some(low) = previous.take() {
                    at += 1;
                    if pattern[at] == b'\\' {
                        at += 1;
                    }
                    let high = *pattern.get(at)?;
                    let range = low..=high;
                    found |=
                        range.contains(&byte) || upper.is_some_and(|upper| range.contains(&upper));
                    at += 1;
                    continue;
                }
            }
            if pattern[at..].starts_with(b"[:") {
                let close = at + 2 + pattern[at + 2..].iter().position(|&byte| byte == b']')?;
                if let Some(name) = pattern[at + 2..close].strip_suffix(b":") {
                    let is_in = posix_class(name)?;
                    found |= is_in(&byte) || (name == b"upper" && upper.is_some());
                    previous = None;
                    at = close + 1;
                    continue;
                }
            }
            if current == b'\\' {
                at += 1;
                current = *pattern.get(at)?;
            }
            found |= current == byte;
            previous = Some(current);
            at += 1;
        }
    }
}

fn posix_class(name: &[u8]) -> Option<fn(&u8) -> bool> {
    Some(match name {
        b"alnum" => u8::is_ascii_alphanumeric,
        b"alpha" => u8::is_ascii_alphabetic,
        b"blank" => |byte| matches!(byte, b' ' | b'\t'),
        b"cntrl" => u8::is_ascii_control,
        b"digit" => u8::is_ascii_digit,
        b"graph" => u8::is_ascii_graphic,
        b"lower" => u8::is_ascii_lowercase,
        b"print" => |byte| byte.is_ascii_graphic() || *byte == b' ',
        b"punct" => u8::is_ascii_punctuation,
        b"space" => |byte| is_blank(*byte),
        b"upper" => u8::is_ascii_uppercase,
        b"xdigit" => u8::is_ascii_hexdigit,
        _ => return None,
    })
}

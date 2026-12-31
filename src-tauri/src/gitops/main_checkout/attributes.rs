// ABOUTME: Whether Git's attributes put an external filter on a path, as the working tree gives them
// ABOUTME: and as a commit gives them (§3.2c (5)). Follows Git's own rules, which libgit2's do not.

use std::collections::{BTreeMap, HashMap, HashSet};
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

impl Source {
    fn parse(bytes: &[u8]) -> Source {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        Source(
            bytes
                .split(|&byte| byte == b'\n')
                // Git ignores a longer line, and the limit bounds how deep a pattern recurses.
                .filter(|line| line.len() < MAX_LINE)
                .filter_map(parse_line)
                .collect(),
        )
    }
}

/// A line of an attributes file, or `None` where Git takes nothing from it.
fn parse_line(line: &[u8]) -> Option<Line> {
    let start = line.iter().position(|&byte| !is_blank(byte))?;
    let line = &line[start..];
    if line[0] == b'#' {
        return None;
    }
    let quoted = (line[0] == b'"').then(|| unquote(line)).flatten();
    if quoted.is_none() {
        if let Some(definition) = line.strip_prefix(MACRO_PREFIX) {
            let (name, rest) = first_word(definition);
            return is_attribute_name(name)
                .then(|| assignments(rest))
                .flatten()
                .map(|assigned| Line::Macro(name.to_vec(), assigned));
        }
    }
    let (name, rest) = quoted.unwrap_or_else(|| {
        let (name, rest) = first_word(line);
        (name.to_vec(), rest)
    });
    // Git ignores a negative pattern, and one that only a folder can match.
    if name.starts_with(b"!") || name.ends_with(b"/") {
        return None;
    }
    Some(Line::Pattern(name, assignments(rest)?))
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
        let (name, state) = match word[0] {
            b'-' => (&word[1..], State::Unset),
            b'!' => (&word[1..], State::Unspecified),
            _ => match word.iter().position(|&byte| byte == b'=') {
                Some(equals) => (&word[..equals], State::Value),
                None => (word, State::Set),
            },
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
    /// The commit's `.gitattributes` files, by the identity of their path.
    committed: BTreeMap<String, Vec<u8>>,
    /// The working tree's and the commit's `.gitattributes` of each folder read so far.
    folders: HashMap<String, [Source; 2]>,
}

impl<'a> Attributes<'a> {
    pub fn load(
        repo: &'a Repository,
        workdir: &'a Path,
        index: &'a Index,
        commit: &BTreeMap<String, Blob>,
        rules: NameRules,
    ) -> Result<Attributes<'a>, CheckpointError> {
        let mut outside = Vec::new();
        for file in outside_files(repo, workdir)? {
            outside.extend(read_attributes(&file)?.map(|bytes| Source::parse(&bytes)));
        }
        let info = read_attributes(&repo.commondir().join("info").join("attributes"))?;
        let mut committed = BTreeMap::new();
        for (path, blob) in commit {
            let identity = rules.identity(path);
            if identity.rsplit('/').next() == Some(FILE) {
                let content = repo.find_blob(blob.id)?.content().to_vec();
                committed.insert(identity.into_owned(), content);
            }
        }
        Ok(Attributes {
            workdir,
            index,
            repo,
            rules,
            outside,
            info: Source::parse(&info.unwrap_or_default()),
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
        Ok((0..2).any(|view| {
            // Lowest rank first, each with the part of `path` its patterns are matched against.
            let mut sources: Vec<(&Source, &str)> =
                self.outside.iter().map(|source| (source, path)).collect();
            sources.extend(folders.iter().map(|folder| {
                let below = path[folder.len()..].trim_start_matches('/');
                (&self.folders[*folder][view], below)
            }));
            sources.push((&self.info, path));
            gives_filter_a_value(&sources, path, self.rules.ignores_case)
        }))
    }

    fn read_folder(&self, folder: &str) -> Result<[Source; 2], CheckpointError> {
        let file = match folder {
            "" => FILE.to_string(),
            folder => format!("{folder}/{FILE}"),
        };
        // Git takes the index's copy of a file that the working tree does not have.
        let working = match read_attributes(&self.workdir.join(&file))? {
            Some(bytes) => bytes,
            None => match self.index.get_path(Path::new(&file), 0) {
                Some(entry) => self.repo.find_blob(entry.id)?.content().to_vec(),
                None => Vec::new(),
            },
        };
        let committed = self.committed.get(self.rules.identity(&file).as_ref());
        Ok([
            Source::parse(&working),
            Source::parse(committed.map_or(&[], Vec::as_slice)),
        ])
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

/// Resolves `filter` as Git does: from the highest rank down, the first assignment of each
/// attribute stands, and a macro that is set assigns its own attributes in its place.
fn gives_filter_a_value(sources: &[(&Source, &str)], path: &str, ignores_case: bool) -> bool {
    let mut macros: HashMap<&[u8], &Assignments> = HashMap::new();
    // A file below the working directory's own may not define a macro. Its patterns match against
    // less than the whole path.
    for (source, _) in sources.iter().filter(|(_, below)| *below == path) {
        for line in &source.0 {
            if let Line::Macro(name, assigned) = line {
                macros.insert(name, assigned);
            }
        }
    }
    let mut known: HashMap<&[u8], &State> = HashMap::new();
    for (source, below) in sources.iter().rev() {
        for line in source.0.iter().rev() {
            if let Line::Pattern(pattern, assigned) = line {
                if matches_path(pattern, below.as_bytes(), ignores_case) {
                    assign(assigned, &macros, &mut known);
                }
            }
        }
    }
    known.get(FILTER) == Some(&&State::Value)
}

fn assign<'a>(
    assigned: &'a Assignments,
    macros: &HashMap<&[u8], &'a Assignments>,
    known: &mut HashMap<&'a [u8], &'a State>,
) {
    for (name, state) in assigned.iter().rev() {
        if !known.contains_key(name.as_slice()) {
            known.insert(name, state);
            if *state == State::Set {
                if let Some(expansion) = macros.get(name.as_slice()) {
                    assign(expansion, macros, known);
                }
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
        let next = self.text.get(from).copied();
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
                    && (after.is_empty() || after.starts_with(b"/"));
                // `**/` also matches no folder at all.
                if crosses && !after.is_empty() && self.matches(at + 1, from) {
                    return true;
                }
                self.matches(at, from)
                    || next.is_some_and(|byte| {
                        (crosses || byte != b'/') && self.matches(first, from + 1)
                    })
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
                    token => Some(token),
                };
                next.zip(literal).is_some_and(|(byte, literal)| {
                    byte == literal || (self.ignores_case && byte.eq_ignore_ascii_case(&literal))
                }) && self.matches(at + 1, from + 1)
            }
        }
    }

    /// Where the pattern goes on after the class that starts at `at`, if `byte` is in it.
    fn class(&self, mut at: usize, byte: u8) -> Option<usize> {
        let pattern = self.pattern;
        let negated = matches!(pattern.get(at), Some(b'!' | b'^'));
        at += usize::from(negated);
        let forms = if self.ignores_case {
            [byte.to_ascii_lowercase(), byte.to_ascii_uppercase()]
        } else {
            [byte, byte]
        };
        let mut found = false;
        let mut first = true;
        loop {
            let mut low = *pattern.get(at)?;
            if low == b']' && !first {
                return (found != negated).then_some(at + 1);
            }
            first = false;
            if pattern[at..].starts_with(b"[:") {
                let close = at + 2 + pattern[at + 2..].iter().position(|&byte| byte == b']')?;
                if let Some(name) = pattern[at + 2..close].strip_suffix(b":") {
                    let is_in = posix_class(name)?;
                    found |= forms.iter().any(is_in);
                    at = close + 1;
                    continue;
                }
            }
            if low == b'\\' {
                at += 1;
                low = *pattern.get(at)?;
            }
            let mut high = low;
            if pattern.get(at + 1) == Some(&b'-') && pattern.get(at + 2).is_some_and(|&b| b != b']')
            {
                at += 2;
                if pattern[at] == b'\\' {
                    at += 1;
                }
                high = *pattern.get(at)?;
            }
            found |= forms.iter().any(|form| (low..=high).contains(form));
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

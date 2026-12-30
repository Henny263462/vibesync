use std::collections::BTreeSet;

const DEVICES: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];
const IGNORED: &[&str] = &["desktop.ini", "thumbs.db"];
const LONGEST: usize = 220;

pub fn lower(path: &str) -> String {
    path.to_lowercase()
}

fn is_fine(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    let mut letters = stem.chars();
    let port = letters.by_ref().take(3).collect::<String>();
    let numbered = matches!(port.as_str(), "com" | "lpt") && letters.next().is_some_and(|last| last.is_numeric()) && letters.next().is_none();
    let odd = |letter: char| letter.is_control() || matches!(letter, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/' | '\u{202e}');
    !name.is_empty() && !name.contains(odd) && !name.ends_with(['.', ' ']) && !numbered && !DEVICES.contains(&stem.as_str())
}

fn is_short(name: &str) -> bool {
    let (stem, ending) = name.split_once('.').unwrap_or((name, ""));
    let digits = stem.rsplit_once('~').is_some_and(|(_, last)| !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit()));
    digits && stem.chars().count() <= 8 && ending.chars().count() <= 3
}

pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$") || IGNORED.contains(&name.to_lowercase().as_str())
}

pub fn is_safe(path: &str) -> bool {
    path.chars().count() <= LONGEST && path.split('/').all(|name| is_fine(name) && !is_hidden(name) && !is_short(name))
}

pub fn conflict(path: &str, word: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(folder, name)| (folder, name));
    let (stem, ending) = name.rsplit_once('.').map_or((name, String::new()), |(stem, ending)| (stem, format!(".{ending}")));
    let place = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    let named = |number: usize| {
        let number = if number < 2 { String::new() } else { format!(" {number}") };
        format!("{place}{stem} ({word}{number}){ending}")
    };
    (1..).map(named).find(|path| !is_taken(&lower(path))).unwrap_or_default()
}

pub fn assign(wanted: &[(String, String)], word: &str) -> Vec<(String, String)> {
    let mut order: Vec<_> = wanted.iter().map(|(id, path)| (lower(path), id, path)).collect();
    order.sort();
    let mut taken: BTreeSet<String> = order.iter().map(|(path, _, _)| path.clone()).collect();
    let (mut used, mut out) = (BTreeSet::new(), Vec::new());
    for (key, id, path) in order {
        if used.insert(key) {
            out.push((id.clone(), path.clone()));
        } else {
            let path = conflict(path, word, |path| taken.contains(path));
            taken.insert(lower(&path));
            out.push((id.clone(), path));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_dangerous_names_out() {
        for path in ["Maths/Curves.md", "Übung 1/a b.md", "com/x.md", "a.b.c", "Content/x", "a~b.md", "about ~10 things.md"] {
            assert!(is_safe(path), "{path}");
        }
        let bad = [
            "../x",
            "a/../../x",
            "/x",
            "C:/x",
            "C:x",
            "a\\b",
            "",
            "a//b",
            ".vibenote/x",
            "a/.git/x",
            "x:y",
            "nul",
            "Con.md",
            "com1.txt",
            "x.",
            "x ",
            "a/ /b",
        ];
        for path in bad.iter().chain(&["LPT9", "~$x.docx", "a/\u{202e}gpj.exe", "a\nb", "COM².md", "GIT~1/hooks/x", "a/VIBENO~1/x", "LONGN~12.MD"])
        {
            assert!(!is_safe(path), "{path:?}");
        }
        assert!(!is_safe(&"x".repeat(300)));
    }

    #[test]
    fn gives_each_file_its_own_place() {
        let wanted = [("b", "A.md"), ("a", "a.md"), ("c", "a.md"), ("d", "a (conflict).md")].map(|(id, path)| (id.into(), path.into()));
        let done = assign(&wanted, "conflict");
        let find = |id: &str| done.iter().find(|(own, _)| own == id).unwrap().1.clone();
        assert_eq!((find("a"), find("d")), ("a.md".into(), "a (conflict).md".into()));
        assert_eq!((find("b"), find("c")), ("A (conflict 2).md".into(), "a (conflict 3).md".into()));
    }
}

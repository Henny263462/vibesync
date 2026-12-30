use loro::{LoroResult, LoroText};
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};
use std::hash::Hash;
use std::time::{Duration, Instant};

const LINES: Duration = Duration::from_millis(400);
const LETTERS: Duration = Duration::from_millis(100);

fn steps<T: Hash + Ord>(old: &[T], new: &[T], time: Duration) -> Vec<DiffOp> {
    capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(Instant::now() + time))
}

fn split(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut last) = (0, None);
    for (at, letter) in line.char_indices() {
        let kind = if letter.is_alphabetic() {
            Some(0)
        } else if letter.is_whitespace() {
            Some(1)
        } else {
            None
        };
        if at > 0 && (kind.is_none() || kind != last) {
            out.push(&line[start..at]);
            start = at;
        }
        last = kind;
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

fn count(parts: &[&str]) -> usize {
    parts.iter().map(|part| part.chars().count()).sum()
}

fn is_related(old: &[&str], new: &[&str]) -> bool {
    let (before, after) = (old.concat(), new.concat());
    let grown = |short: &str, long: &str| !short.is_empty() && (long.starts_with(short) || long.ends_with(short));
    if grown(&before, &after) || grown(&after, &before) {
        return true;
    }
    let same: usize =
        steps(old, new, LETTERS).iter().filter(|step| matches!(step, DiffOp::Equal { .. })).map(|step| count(&old[step.old_range()])).sum();
    same * 4 > count(old) + count(new)
}

fn apply(text: &LoroText, at: usize, old: &[&str], new: &[&str], deep: usize) -> LoroResult<usize> {
    let mut at = at;
    for step in steps(old, new, if deep == 0 { LINES } else { LETTERS }) {
        let (gone, come) = (&old[step.old_range()], &new[step.new_range()]);
        let mut fresh = count(come);
        match step {
            DiffOp::Equal { .. } => {}
            DiffOp::Replace { .. } if deep < 2 => {
                let (gone, come) = (gone.concat(), come.concat());
                let parts = |text: &'_ str| -> Vec<String> {
                    if deep == 0 { split(text).into_iter().map(String::from).collect() } else { text.chars().map(String::from).collect() }
                };
                let (gone, come) = (parts(&gone), parts(&come));
                let (gone, come): (Vec<&str>, Vec<&str>) = (gone.iter().map(String::as_str).collect(), come.iter().map(String::as_str).collect());
                if is_related(&gone, &come) {
                    fresh = apply(text, at, &gone, &come, deep + 1)? - at;
                } else {
                    text.insert(at, &come.concat())?;
                    text.delete(at + fresh, count(&gone))?;
                }
            }
            _ => {
                text.insert(at, &come.concat())?;
                text.delete(at + fresh, count(gone))?;
            }
        }
        at += fresh;
    }
    Ok(at)
}

pub fn set_text(text: &LoroText, new: &str) -> LoroResult<()> {
    let old = text.to_string();
    if old == new {
        return Ok(());
    }
    let (old, new): (Vec<&str>, Vec<&str>) = (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    apply(text, 0, &old, &new, 0).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::{ExportMode, LoroDoc};

    fn both(start: &str, one: &str, two: &str) -> String {
        let first = LoroDoc::new();
        set_text(&first.get_text("x"), start).unwrap();
        let second = first.fork();
        set_text(&first.get_text("x"), one).unwrap();
        set_text(&second.get_text("x"), two).unwrap();
        assert_eq!((first.get_text("x").to_string().as_str(), second.get_text("x").to_string().as_str()), (one, two));
        first.import(&second.export(ExportMode::all_updates()).unwrap()).unwrap();
        first.get_text("x").to_string()
    }

    #[test]
    fn whole_lines_stay_whole() {
        let done = both("ben-1\nben-2\n", "ben-1\nanna-3\nben-2\n", "ben-1\nben-3\nben-2\n");
        assert!(["ben-1\nanna-3\nben-3\nben-2\n", "ben-1\nben-3\nanna-3\nben-2\n"].contains(&done.as_str()), "{done}");
    }

    #[test]
    fn words_in_one_line_merge() {
        assert_eq!(
            both("Der Hund läuft schnell.\n", "Der große Hund läuft schnell.\n", "Der Hund läuft sehr schnell.\n"),
            "Der große Hund läuft sehr schnell.\n"
        );
        assert_eq!(both("a 😀 b", "a 😀😀 b", "ä 😀 b\nneu"), "ä 😀😀 b\nneu");
        assert_eq!(both("weg\nbleibt\n", "bleibt\n", "weg\nbleibt!\n"), "bleibt!\n");
        assert_eq!(both("x", "", "xy"), "y");
    }

    #[test]
    fn big_changes_do_not_stall() {
        let start = Instant::now();
        let text = |by: usize| (0..200_000_usize).map(|at| char::from_u32(0x4e00 + (at * at * by % 9973) as u32).unwrap()).collect::<String>();
        let own = LoroDoc::new().get_text("x");
        set_text(&own, &text(3)).unwrap();
        set_text(&own, &text(7)).unwrap();
        assert_eq!(own.to_string(), text(7));
        assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
    }
}

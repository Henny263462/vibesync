use crate::list;
use std::collections::HashSet;
use vibesync::loro::{LoroDoc, LoroResult, LoroValue};
use vibesync::{Doc, Result};

const MARK: &str = "data-format=\"vibenote/ink@";
const END: &str = "</svg>";

pub struct Sketch {
    head: String,
    lines: Vec<(String, String)>,
}

fn attribute<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let start = line.find(&format!(" {name}=\""))? + name.len() + 3;
    line[start..].split('"').next()
}

fn is_line(line: &str) -> bool {
    line.starts_with('<') && line.ends_with("/>") && line.matches('<').count() == 1 && !line.contains('\n')
}

pub fn is_ink(text: &str) -> bool {
    text.starts_with("<svg ") && text.lines().next().is_some_and(|line| line.contains(MARK))
}

pub fn parse(text: &str) -> Option<Sketch> {
    let body = text.strip_suffix('\n').unwrap_or(text).strip_suffix(END).filter(|_| is_ink(text))?;
    let (mut sketch, mut seen) = (Sketch { head: String::new(), lines: Vec::new() }, HashSet::new());
    for line in body.lines() {
        match attribute(line, "id").filter(|id| is_line(line) && !id.is_empty()) {
            Some(id) if seen.insert(id.to_owned()) => sketch.lines.push((id.into(), line.into())),
            None if sketch.lines.is_empty() => {
                sketch.head.push_str(line);
                sketch.head.push('\n');
            }
            _ => return None,
        }
    }
    Some(sketch)
}

pub fn apply(loro: &LoroDoc, sketch: &Sketch, fill: bool) -> LoroResult<()> {
    let (map, order, base) = (loro.get_map("strokes"), loro.get_list("order"), loro.get_map("base"));
    let text = |value: Option<vibesync::loro::ValueOrContainer>| value.and_then(|value| value.into_value().ok()?.into_string().ok());
    let old = text(base.get("head"));
    if old.as_ref().is_none_or(|old| old.as_str() != sketch.head && !fill) {
        base.insert("head", sketch.head.as_str())?;
    }
    let mut keys: Vec<String> = sketch.lines.iter().map(|(id, _)| id.clone()).collect();
    for (id, line) in &sketch.lines {
        let own = text(map.get(id));
        if own.as_ref().is_none_or(|own| own.as_str() != line && !fill) {
            map.insert(id, line.as_str())?;
        }
    }
    if fill {
        let own = list::read(&order);
        keys.retain(|key| !own.contains(key));
        keys.splice(0..0, own);
    } else {
        let wanted: HashSet<&String> = keys.iter().collect();
        let gone: Vec<String> = map.keys().map(|id| id.to_string()).filter(|id| !wanted.contains(id)).collect();
        gone.iter().try_for_each(|id| map.delete(id))?;
    }
    list::write(&order, &keys)
}

fn lines(loro: &LoroDoc) -> Vec<(String, String)> {
    let LoroValue::Map(all) = loro.get_map("strokes").get_value() else { return Vec::new() };
    let line = |id: String| {
        let line = all.get(&id)?.as_string()?.to_string();
        (is_line(&line) && attribute(&line, "id") == Some(&id)).then_some((id, line))
    };
    list::read(&loro.get_list("order")).into_iter().filter_map(line).collect()
}

fn frame(line: &str) -> Option<[f32; 4]> {
    let wide: f32 = attribute(line, "stroke-width")?.parse().ok()?;
    let spots: Vec<f32> = attribute(line, "points")?.split([' ', ',']).map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let (spots, rest) = spots.as_chunks::<2>();
    let start = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    let all = spots.iter().fold(start, |all, [x, y]| [all[0].min(*x), all[1].min(*y), all[2].max(*x), all[3].max(*y)]);
    (rest.is_empty() && !spots.is_empty()).then(|| [all[0] - wide, all[1] - wide, all[2] + wide, all[3] + wide])
}

fn set(head: &mut String, name: &str, value: &str) {
    let start = head.find(&format!(" {name}=\"")).map(|at| at + name.len() + 3);
    if let Some((start, end)) = start.and_then(|start| Some((start, start + head[start..].find('"')?))) {
        head.replace_range(start..end, value);
    }
}

pub fn render(loro: &LoroDoc) -> String {
    let lines = lines(loro);
    let head = loro.get_map("base").get("head").and_then(|head| head.into_value().ok()?.into_string().ok());
    let mut head = head.map(|head| head.to_string()).unwrap_or_default();
    let join = |one: [f32; 4], two: [f32; 4]| [one[0].min(two[0]), one[1].min(two[1]), one[2].max(two[2]), one[3].max(two[3])];
    if let Some(all) = lines.iter().map(|(_, line)| frame(line)).collect::<Option<Vec<_>>>().and_then(|all| all.into_iter().reduce(join)) {
        let [left, top, right, bottom] = [all[0].floor(), all[1].floor(), all[2].ceil(), all[3].ceil()];
        let (wide, high) = (right - left, bottom - top);
        set(&mut head, "viewBox", &format!("{left} {top} {wide} {high}"));
        set(&mut head, "width", &wide.to_string());
        set(&mut head, "height", &high.to_string());
    }
    let body: String = lines.into_iter().flat_map(|(_, line)| [line, "\n".into()]).collect();
    format!("{head}{body}{END}\n")
}

pub fn strokes(doc: &Doc) -> Vec<(String, String)> {
    lines(doc.loro())
}

pub fn put(doc: &Doc, id: &str, line: &str) -> Result<()> {
    if !is_line(line) || attribute(line, "id") != Some(id) || id.is_empty() {
        return Err(vibesync::Error::Name);
    }
    doc.edit(|loro| {
        let map = loro.get_map("strokes");
        if map.get(id).is_none() {
            loro.get_list("order").push(id)?;
        }
        map.insert(id, line)
    })
}

pub fn cut(doc: &Doc, id: &str) -> Result<()> {
    doc.edit(|loro| {
        let order = loro.get_list("order");
        let LoroValue::List(all) = order.get_value() else { return Ok(()) };
        for at in (0..all.len()).rev().filter(|at| all[*at].as_string().is_some_and(|own| own.as_str() == id)) {
            order.delete(at, 1)?;
        }
        let map = loro.get_map("strokes");
        if map.get(id).is_some() { map.delete(id) } else { Ok(()) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibesync::loro::ExportMode;

    fn picture(area: &str, size: [u32; 2], strokes: &[(&str, &str)]) -> String {
        let line = |(id, points): &(&str, &str)| format!("<polyline id=\"{id}\" class=\"pen\" stroke-width=\"2\" points=\"{points}\"/>\n");
        let lines: String = strokes.iter().map(line).collect();
        let [wide, high] = size;
        let head = format!("<svg xmlns=\"x\" data-format=\"vibenote/ink@1\" viewBox=\"{area}\" width=\"{wide}\" height=\"{high}\" fill=\"none\">");
        format!("{head}\n<style>x</style>\n{lines}</svg>\n")
    }

    #[test]
    fn strokes_of_two_people_end_in_one_picture() {
        let start = picture("8 8 14 14", [14, 14], &[("a", "10,10 20,20")]);
        let one = LoroDoc::new();
        apply(&one, &parse(&start).unwrap(), false).unwrap();
        assert_eq!(render(&one), start);
        let two = one.fork();
        apply(&one, &parse(&picture("-2 -2 24 24", [24, 24], &[("a", "10,10 20,20"), ("b", "0,0 1,1")])).unwrap(), false).unwrap();
        apply(&two, &parse(&picture("38 38 4 4", [4, 4], &[("c", "40,40")])).unwrap(), false).unwrap();
        one.import(&two.export(ExportMode::all_updates()).unwrap()).unwrap();
        two.import(&one.export(ExportMode::all_updates()).unwrap()).unwrap();
        assert_eq!(render(&one), render(&two));
        let done = render(&one);
        assert!(done.contains("id=\"b\"") && done.contains("id=\"c\"") && !done.contains("id=\"a\""));
        assert!(done.contains("viewBox=\"-2 -2 44 44\" width=\"44\" height=\"44\""), "{done}");
    }

    #[test]
    fn leaves_other_pictures_alone() {
        assert!(parse("<svg xmlns=\"x\">\n</svg>\n").is_none());
        let twice = picture("0 0 1 1", [1, 1], &[("a", "1,1"), ("a", "2,2")]);
        assert!(parse(&twice).is_none());
        let nested = picture("0 0 1 1", [1, 1], &[("a", "1,1")]).replace("</svg>", "<g>\n</g>\n</svg>");
        assert!(parse(&nested).is_none());
        assert!(!is_line("<a/><script id=\"x\"/>"));
    }
}

use crate::list;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use vibesync::loro::{LoroDoc, LoroResult, LoroValue};

const DEEPEST: usize = 120;
const NAMES: [&str; 2] = ["id", "dir"];

#[derive(Default)]
struct Flat {
    fields: BTreeMap<String, Value>,
    lists: BTreeMap<String, (String, Vec<String>)>,
}

fn step(at: &str, name: &str) -> String {
    format!("{at}/{}", name.replace('~', "~0").replace('/', "~1"))
}

fn named(items: &[Value]) -> Option<(String, Vec<String>)> {
    let unique = |keys: Vec<String>| {
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        (sorted.len() == keys.len() && !keys.is_empty()).then_some(keys)
    };
    let text = |value: &Value| value.as_str().map(String::from);
    if let Some(keys) = items.iter().map(text).collect::<Option<Vec<_>>>().and_then(unique) {
        return Some((String::new(), keys));
    }
    NAMES.iter().find_map(|name| {
        let keys = items.iter().map(|item| item.get(name).and_then(text)).collect::<Option<Vec<_>>>()?;
        Some(((*name).to_owned(), unique(keys)?))
    })
}

fn flatten(at: &str, value: Value, out: &mut Flat, known: &BTreeMap<String, String>) {
    match value {
        Value::Object(fields) if !fields.is_empty() => fields.into_iter().for_each(|(name, value)| flatten(&step(at, &name), value, out, known)),
        Value::Array(items) => match (named(&items), known.get(at)) {
            (Some((name, keys)), _) => {
                if !name.is_empty() {
                    for (key, item) in keys.iter().zip(items) {
                        flatten(&step(at, key), item, out, known);
                    }
                }
                out.lists.insert(at.into(), (name, keys));
            }
            (None, Some(name)) if items.is_empty() => drop(out.lists.insert(at.into(), (name.clone(), Vec::new()))),
            _ => drop(out.fields.insert(at.into(), Value::Array(items))),
        },
        other => drop(out.fields.insert(at.into(), other)),
    }
}

fn lists(loro: &LoroDoc) -> BTreeMap<String, String> {
    let LoroValue::Map(all) = loro.get_map("lists").get_value() else { return BTreeMap::new() };
    all.iter().filter_map(|(at, name)| Some((at.to_string(), name.as_string()?.to_string()))).collect()
}

fn fields(loro: &LoroDoc) -> BTreeMap<String, Value> {
    let LoroValue::Map(all) = loro.get_map("fields").get_deep_value() else { return BTreeMap::new() };
    all.iter().filter_map(|(at, value)| Some((at.to_string(), serde_json::to_value(value).ok()?))).collect()
}

fn order(loro: &LoroDoc, at: &str) -> vibesync::loro::LoroList {
    loro.get_list(format!("list:{}", at.replace('/', "\u{1}")).as_str())
}

pub fn parse(data: &[u8]) -> Option<Value> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    serde_json::from_slice(data).ok().filter(|value: &Value| value.is_object())
}

pub fn apply(loro: &LoroDoc, value: Value, fill: bool) -> LoroResult<()> {
    let (old_lists, old, mut new) = (lists(loro), fields(loro), Flat::default());
    flatten("", value, &mut new, &old_lists);
    let (map, kinds) = (loro.get_map("fields"), loro.get_map("lists"));
    for (at, value) in &new.fields {
        if old.get(at) != Some(value) && !(fill && old.contains_key(at)) {
            map.insert(at, LoroValue::from(value.clone()))?;
        }
    }
    for (at, (name, keys)) in &new.lists {
        if old_lists.get(at) != Some(name) {
            kinds.insert(at, name.as_str())?;
        }
        let list = order(loro, at);
        let mut keys = keys.clone();
        if fill {
            let own = list::read(&list);
            keys.retain(|key| !own.contains(key));
            keys.splice(0..0, own);
        }
        list::write(&list, &keys)?;
    }
    if !fill {
        old.keys().filter(|at| !new.fields.contains_key(*at)).try_for_each(|at| map.delete(at))?;
        old_lists.keys().filter(|at| !new.lists.contains_key(*at)).try_for_each(|at| kinds.delete(at))?;
    }
    Ok(())
}

#[derive(Default)]
struct Tree {
    value: Option<Value>,
    list: Option<(String, Vec<String>)>,
    under: BTreeMap<String, Tree>,
}

impl Tree {
    fn at(&mut self, path: &str) -> &mut Self {
        path.split('/').skip(1).fold(self, |tree, name| tree.under.entry(name.replace("~1", "/").replace("~0", "~")).or_default())
    }

    fn build(mut self) -> Value {
        if let Some((name, keys)) = self.list {
            let item = |key: String| {
                if name.is_empty() {
                    return Some(Value::String(key));
                }
                let mut item = self.under.remove(&key)?.build();
                item.as_object_mut()?.insert(name.clone(), Value::String(key));
                Some(item)
            };
            return keys.into_iter().filter_map(item).collect();
        }
        if self.under.is_empty() {
            return self.value.unwrap_or_else(|| Value::Object(Map::new()));
        }
        self.under.into_iter().map(|(name, tree)| (name, tree.build())).collect::<Map<_, _>>().into()
    }
}

pub fn render(loro: &LoroDoc) -> Vec<u8> {
    let mut root = Tree::default();
    let fits = |at: &str| at.bytes().filter(|byte| *byte == b'/').count() <= DEEPEST;
    for (at, value) in fields(loro).into_iter().filter(|(at, _)| fits(at)) {
        root.at(&at).value = Some(value);
    }
    for (at, name) in lists(loro).into_iter().filter(|(at, _)| fits(at)) {
        root.at(&at).list = Some((name, list::read(&order(loro, &at))));
    }
    let mut out = serde_json::to_vec_pretty(&root.build()).unwrap_or_default();
    out.push(b'\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vibesync::loro::ExportMode;

    fn shown(loro: &LoroDoc) -> Value {
        serde_json::from_slice(&render(loro)).unwrap()
    }

    #[test]
    fn every_value_comes_back() {
        let value = json!({ "format": "x@1", "n": 1.5, "whole": 3, "none": null, "empty": {}, "no": [], "a/b~c": { "deep": [1, 2, { "x": 1 }] },
            "order": ["b", "a"], "pages": [{ "dir": "Z.md", "level": 0, "more": { "x": [] } }, { "dir": "A/b.md", "level": 1 }], "same": ["a", "a"] });
        let loro = LoroDoc::new();
        apply(&loro, value.clone(), false).unwrap();
        assert_eq!(shown(&loro), value);
        let next = json!({ "order": [], "pages": [{ "dir": "A/b.md", "level": 2 }], "empty": { "x": 1 }, "n": [3] });
        apply(&loro, next.clone(), false).unwrap();
        assert_eq!(shown(&loro), next);
    }

    #[test]
    fn a_bottomless_path_is_left_out() {
        let loro = LoroDoc::new();
        apply(&loro, json!({ "a": 1 }), false).unwrap();
        loro.get_map("fields").insert(&"/x".repeat(100_000), 1).unwrap();
        loro.get_map("lists").insert(&"/y".repeat(100_000), "id").unwrap();
        assert_eq!(shown(&loro), json!({ "a": 1 }));
    }

    #[test]
    fn two_people_sort_and_add_pages() {
        let page = |dir: &str, level: u8| json!({ "dir": dir, "level": level });
        let one = LoroDoc::new();
        apply(&one, json!({ "color": "red", "pages": [page("a", 0), page("b", 0), page("c", 0)] }), false).unwrap();
        let two = one.fork();
        apply(&one, json!({ "color": "blue", "pages": [page("c", 0), page("a", 0), page("b", 0), page("new", 0)] }), false).unwrap();
        apply(&two, json!({ "color": "red", "pages": [page("a", 0), page("b", 1)], "icon": "x" }), false).unwrap();
        one.import(&two.export(ExportMode::all_updates()).unwrap()).unwrap();
        two.import(&one.export(ExportMode::all_updates()).unwrap()).unwrap();
        assert_eq!(shown(&one), shown(&two));
        let done = shown(&one);
        assert_eq!((&done["color"], &done["icon"]), (&json!("blue"), &json!("x")));
        let mut pages = done["pages"].as_array().unwrap().clone();
        pages.retain(|page| page["dir"] != "c");
        assert_eq!(pages, [page("a", 0), page("b", 1), page("new", 0)]);
    }
}

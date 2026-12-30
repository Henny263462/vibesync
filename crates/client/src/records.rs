use crate::doc::Doc;
use crate::error::{Error, Result};
use loro::{LoroMap, LoroValue};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const HERE: &str = "";

fn key(id: &str, field: &str) -> String {
    format!("{id}/{field}")
}

fn fields(item: &impl Serialize) -> Result<Map<String, Value>> {
    match serde_json::to_value(item) {
        Ok(Value::Object(fields)) => Ok(fields),
        _ => Err(Error::local("a record needs fields")),
    }
}

fn rows(map: &LoroMap) -> BTreeMap<String, Map<String, Value>> {
    let mut out: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut here = Vec::new();
    if let LoroValue::Map(all) = map.get_deep_value() {
        for (name, value) in all.iter() {
            let Some((id, field)) = name.split_once('/') else { continue };
            if field == HERE {
                here.push(id.to_owned());
            } else if let Ok(value) = serde_json::to_value(value) {
                out.entry(id.to_owned()).or_default().insert(field.to_owned(), value);
            }
        }
    }
    let mut kept: BTreeMap<_, _> = here.into_iter().map(|id| (id, Map::new())).collect();
    for (id, fields) in out {
        if let Some(own) = kept.get_mut(&id) {
            *own = fields;
        }
    }
    kept
}

impl Doc {
    pub fn put(&self, table: &str, id: &str, item: &impl Serialize) -> Result<()> {
        if id.is_empty() || id.contains('/') {
            return Err(Error::Name);
        }
        let fields = fields(item)?;
        self.edit(|loro| {
            let map = loro.get_map(table);
            let old = |name: &str| map.get(name).map(|value| value.get_deep_value());
            if old(&key(id, HERE)) != Some(LoroValue::Bool(true)) {
                map.insert(&key(id, HERE), true)?;
            }
            for (field, value) in fields {
                let (name, value) = (key(id, &field), LoroValue::from(value));
                if old(&name).as_ref() != Some(&value) {
                    map.insert(&name, value)?;
                }
            }
            Ok(())
        })
    }

    pub fn cut(&self, table: &str, id: &str) -> Result<()> {
        self.edit(|loro| {
            let map = loro.get_map(table);
            let start = key(id, HERE);
            let names: Vec<String> = map.keys().map(|name| name.to_string()).filter(|name| name.starts_with(&start)).collect();
            names.iter().try_for_each(|name| map.delete(name))
        })
    }

    pub fn all<T: DeserializeOwned>(&self, table: &str) -> BTreeMap<String, T> {
        let read = |(id, fields)| serde_json::from_value(Value::Object(fields)).ok().map(|item| (id, item));
        rows(&self.cell.loro.get_map(table)).into_iter().filter_map(read).collect()
    }

    pub fn one<T: DeserializeOwned>(&self, table: &str, id: &str) -> Option<T> {
        let mut rows = rows(&self.cell.loro.get_map(table));
        serde_json::from_value(Value::Object(rows.remove(id)?)).ok()
    }
}

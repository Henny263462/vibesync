use std::collections::HashSet;
use vibesync::loro::{LoroList, LoroResult, LoroValue};

pub fn read(list: &LoroList) -> Vec<String> {
    let mut seen = HashSet::new();
    let text = |value: LoroValue| if let LoroValue::String(text) = value { Some(text.to_string()) } else { None };
    let LoroValue::List(all) = list.get_value() else { return Vec::new() };
    all.iter().cloned().filter_map(text).filter(|item| seen.insert(item.clone())).collect()
}

pub fn write(list: &LoroList, new: &[String]) -> LoroResult<()> {
    let LoroValue::List(all) = list.get_value() else { return Ok(()) };
    let mut own: Vec<Option<String>> = all.iter().map(|item| item.as_string().map(|text| text.to_string())).collect();
    let (wanted, mut seen): (HashSet<&String>, _) = (new.iter().collect(), HashSet::new());
    for at in (0..own.len()).rev() {
        let keep = own[at].as_ref().is_some_and(|item| wanted.contains(item) && seen.insert(item.clone()));
        if !keep {
            list.delete(at, 1)?;
            own.remove(at);
        }
    }
    for (at, item) in new.iter().enumerate() {
        if own.get(at).is_some_and(|own| own.as_ref() == Some(item)) {
            continue;
        }
        if let Some(old) = own.iter().skip(at).position(|own| own.as_ref() == Some(item)) {
            if old == 1 && new.get(at + 1).map(Some) != Some(own[at].as_ref()) {
                list.delete(at, 1)?;
                let moved = own.remove(at).unwrap_or_default();
                let to = new.iter().skip(at).position(|item| *item == moved).map_or(own.len(), |to| (at + to).min(own.len()));
                list.insert(to, moved.as_str())?;
                own.insert(to, Some(moved));
                continue;
            }
            list.delete(at + old, 1)?;
            own.remove(at + old);
        }
        list.insert(at, item.as_str())?;
        own.insert(at, Some(item.clone()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibesync::loro::LoroDoc;

    fn items(text: &str) -> Vec<String> {
        text.chars().map(String::from).collect()
    }

    #[test]
    fn reaches_every_order() {
        let mut seed = 3_u32;
        let mut dice = |most: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % most
        };
        let list = LoroDoc::new().get_list("x");
        for _ in 0..500 {
            let mut pool = items("abcdefgh");
            let new: Vec<String> = (0..dice(9)).map(|_| pool.remove(dice(pool.len()))).collect();
            write(&list, &new).unwrap();
            assert_eq!(read(&list), new);
            assert_eq!(list.len(), new.len());
        }
    }
}

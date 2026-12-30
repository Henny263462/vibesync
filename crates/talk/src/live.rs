use crate::Bytes;
use crate::change::Change;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Up {
    Say { space: String, epoch: u32, data: Bytes },
    Beat {},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Down {
    Hello { peer: u64 },
    Changes { space: String, prev: u64, changes: Vec<Change> },
    Said { space: String, peer: u64, user: i64, epoch: u32, data: Bytes },
    Gone { peer: u64 },
    Spaces {},
    Beat {},
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_trip() {
        let change = Change { seq: 3, doc: "a".into(), epoch: 1, data: vec![0, 255].into() };
        for down in [Down::Hello { peer: 7 }, Down::Spaces {}, Down::Changes { space: "s".into(), prev: 2, changes: vec![change] }] {
            assert_eq!(crate::unpack::<Down>(&crate::pack(&down)), Some(down));
        }
    }
}

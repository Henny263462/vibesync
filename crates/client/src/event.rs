#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    SignedOut,
    Offline,
    Working,
    Live,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Full,
    Large,
    Unreadable,
    Keys,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    State(State),
    Account,
    Spaces,
    Changed { space: String, doc: String },
    Said { space: String, peer: u64, user: i64, data: Vec<u8> },
    Gone { peer: u64 },
    Trouble { space: String, what: Trouble },
}

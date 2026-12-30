# Build VibeSync into an app

```toml
[dependencies]
vibesync = { git = "https://github.com/Henny263462/vibesync", tag = "v0.1.0" }
vibesync-folder = { git = "https://github.com/Henny263462/vibesync", tag = "v0.1.0" }
```

`vibesync` is for apps that keep records, such as VibeTasks. `vibesync-folder` comes on top for apps whose data is a folder of files, such as VibeNote. Use `vibesync::loro` instead of an own version of Loro.

`crates/client/examples/probe.rs` is a complete small program. The tests in `crates/client/tests/all` and `crates/folder/tests/all` show every call.

## The parts

- A **space** is what people share: one notebook, one list. Everybody in it is `Owner`, `Editor` or `Viewer`
- A **document** is a piece of a space that is merged by itself: a page, a drawing, the records of a list. You name it, for example `"book"`
- A **file** is anything large that is only replaced as a whole
- A **message** is not stored. Use it for cursors

## Start and account

```rust
let (sync, mut events) = Sync::open(Setup::new("vibetasks", data_folder.join("sync")))?;
```

Do this once and keep `sync`. It is cheap to clone, has its own threads and connects by itself. It needs no Tokio in the app: the `async` functions run in any executor, such as the one of GPUI. The events arrive on a channel, forward them to the interface.

All Vibe apps of a Windows user share one account. If somebody signs in or out in one app, the others follow within seconds. `sync.me()` tells who is signed in, `sync.state()` is `SignedOut`, `Offline`, `Working` or `Live`.

```rust
let about = sync.about(vibesync::HOME).await?;
let joined = sync.sign_up(SignUp { server, email, name, password, lang, code }).await?;
sync.sign_in(&server, &email, &password).await?;
```

- The field for the server is filled with `vibesync::HOME`, every other address works too
- `about.entry` tells whether a code is needed (`Invite`), an admin has to agree (`Request`) or nobody can sign up (`Closed`)
- Show `joined.rescue` once and let the user copy or save it. It cannot be fetched again
- `joined.state` can be `Confirm` (call `confirm` with the code from the e-mail), `Waiting` or `Active`
- `sign_out` keeps the local data of the app
- Devices, storage and deleting the account are on the web page. A link to it is enough

## Spaces

```rust
let space = sync.make_space("Physik", "vibenote/notebook").await?;
let link = sync.share_link(&space, Role::Editor, 1, 7).await?;
let space = sync.join(&link).await?;
```

`sync.spaces()` lists all spaces of all apps. Only take those with your own `kind` and with `accepted`. Those without `accepted` are invitations: show who sends them and call `accept_space` or `leave_space`. The kinds are `vibenote/notebook` and `vibetasks/list` for what can be shared, and `vibenote/own` and `vibetasks/book` for what belongs only to the user, such as the progress of flashcards. The web page knows these names, a new one needs an entry in `kindName`.

For inviting by address use `find_person` and `add_member`. Show `contact.fingerprint` somewhere in case people want to compare it. For the rest there are `members`, `set_role`, `remove_member`, `links`, `cut_link`, `rename_space`, `remove_space` and `leave_space`.

Never delete local data because a space is gone. Keep it and turn the sync off for it.

## Records

```rust
let book = sync.doc(&space, "book")?;
book.put("tasks", &id, &task)?;
book.cut("tasks", &id)?;
let tasks: BTreeMap<String, Task> = book.all("tasks");
```

- `put` compares field by field with what is there. Two people can change the date and the text of the same task at once, and both stay. A list or an object inside a field is replaced as a whole
- Ids are strings and must be unique in the whole world: `vibesync::fresh_id()`. Counting numbers of two devices collide
- Serialize with `#[serde(default)]`, so that older and newer versions of the app understand each other
- `Event::Changed { space, doc }` tells that something arrived. Compare `doc` with `book.id()` and read again
- `may_edit()` is false for viewers. `put` then fails with `ReadOnly`
- Changes are saved by themselves within moments. Call `sync.save()` when the app closes

Give the user one private space for everything that is only for them, and one space per shared list. Make the private one only after `sync.is_caught_up` or `spaces()` shows that there is none yet from another device.

## Text and cursors

```rust
let page = sync.doc(&space, "page")?;
page.set_text("text", &whole_text)?;
let pin = page.pin("text", cursor);
```

`set_text` finds out by itself what changed. If you know the exact place, use `page.edit(|loro| ...)` with Loro directly.

`pin` turns a position, counted in characters and not in bytes, into something that stays at its letter while others type. `find` turns it back. Send cursors with `sync.say(&space, &data)`, at most about 20 times a second and up to 16 KB. They arrive as `Event::Said` with the number of the user and `peer`, one number per device. Hide a cursor on `Event::Gone { peer }`, and after some seconds without news.

## Undo

Undo must only take back own changes. For text and drawings use `loro::UndoManager` on `page.loro()`, and call `page.touch()` afterwards. For records it is enough to write the old values again with `put`.

## Folders of files

```rust
let mirror = Mirror::start(sync.clone(), Options::new(&space, notebook_folder, memory_file), |note| ...)?;
```

One `Mirror` keeps one folder and one space the same, in both directions. It has its own thread.

- Pass every sync event to `mirror.hear(&event)`, and call `mirror.nudge()` when your own watcher sees a change in the folder
- `memory_file` must lie outside the synced files, for example `.vibenote/sync.bin`. Do not copy it to another folder
- `options.remove` is called instead of deleting a file. Put it into the trash there
- `options.conflict` is the word for the second version, `"conflict"` gives `Page (conflict).md`
- Names that begin with a dot are never synced
- If the folder is missing or suddenly empty, the mirror stops with `Note::NoFolder` or `Note::Emptied` and deletes nothing. To really delete a notebook, call `remove_space`

What happens when both sides change the same file:

| File | Merged |
| --- | --- |
| Text (`.md`, `.txt` and so on) | Letter by letter |
| JSON objects | Field by field. Lists whose entries have an `id` or `dir`, or that contain only different texts, entry by entry |
| Ink of VibeNote (`.svg` with `vibenote/ink@`) | Stroke by stroke. The mirror writes the `viewBox` anew |
| Everything else | Both files stay |

### Open pages

```rust
if let Some(page) = mirror.page("Maths/Curves.md") {
    page.set_text("text", &text)?;
    mirror.edited(&page);
}
```

While a page is open, write into the document, not into the file. The mirror writes the file. Two writers would undo each other. On `Event::Changed` for `page.id()` take over the new text and move the cursor with `pin` and `find`. `mirror.path(doc)` tells which file a document belongs to, also after somebody has renamed it. For drawings there are `vibesync_folder::ink::{strokes, put, cut}`. Send a stroke that is still being drawn with `say`, and `put` it when the pen goes up.

A viewer cannot change anything. If the files change anyway, the mirror restores them and keeps the change as a second file.

## Troubles to show

| Event or note | What to tell |
| --- | --- |
| `State::Offline` | Quietly: changes are kept and sent later. Every new attempt switches to `Working` for a moment, so keep showing offline until `Live` comes |
| `State::SignedOut` | Sign in again. The password has changed or the device was signed out |
| `Trouble::Full` | The storage of the owner is full. Everything is still here, but nothing is sent |
| `Trouble::Large` | One page is larger than 64 MB |
| `Trouble::Unreadable` | A newer version of the app wrote something this one cannot read |
| `Trouble::Keys` | The server sends keys that do not fit. The sync of this space stands still, for safety |
| `Error::KeyChanged` | The key of a person is not the one known so far. Do not share, ask the person |
| `Error::Old` | The app needs an update |
| `Note::Conflict` | There are two versions of a file |
| `Note::Skipped` | This file is not synced, with the reason |

## Test it

```sh
VIBESYNC_DATA=/tmp/vibesync cargo run
```

starts an own server on port 7070. Use two data folders and two different `vault` paths in `Setup`, then two copies of the app behave like two devices. The test helpers in `crates/client/tests/all/host.rs` start a server inside of a test.

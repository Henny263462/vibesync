<p align="center"><img src="docs/logo.svg" width="96" alt="VibeSync"></p>
<h1 align="center">VibeSync</h1>
<p align="center">Keeps the Vibe apps in sync on all your devices and lets you work in them together.</p>
<p align="center"><a href="https://sync.henny.dev">sync.henny.dev</a> · <a href="docs/HOSTING.md">Host it yourself</a> · <a href="docs/APPS.md">For app developers</a> · <a href="https://henny263462.github.io/vibe/">All Vibe apps</a></p>

![Sharing a notebook with other people](docs/shots/space.png)

VibeSync is a small server and a Rust library. The library sits in the app and does the work: it encrypts, merges and keeps everything for the time without a connection. The server passes on what it cannot read.

- **Live.** Several people type and draw in the same page and see each other's cursors. A change arrives in well under a second
- **Offline.** You keep working without a connection. Later both sides are merged
- **Nothing gets lost.** If something cannot be merged, both versions stay
- **Private.** Contents and titles are encrypted on your device. Not even the person who runs the server can read them
- **Yours.** One program and one folder, no other database. Anyone can run it

The web page speaks English and German. There you manage your devices, share notebooks and, as an admin, decide who may sign up.

## Use it

1. Create an account on [sync.henny.dev](https://sync.henny.dev) or on any other VibeSync server
2. Keep the rescue key. If you forget the password, only this key or a device that is still signed in helps
3. Sign in under "Sync" in the settings of the app

Which apps can already do this is listed in their own README.

## Host it yourself

```sh
curl -O https://raw.githubusercontent.com/Henny263462/vibesync/main/docker-compose.yml
docker compose up -d
docker compose logs vibesync
```

The log shows a setup code. Open the page, enter the code and create the admin account. [docs/HOSTING.md](docs/HOSTING.md) explains HTTPS, e-mail, backups and updates.

## What the server sees

| It sees | It does not see |
| --- | --- |
| E-mail addresses and names of the accounts | Texts, drawings, tasks, files |
| Who shares something with whom | Titles of notebooks and lists, names of files |
| Sizes, times and IP addresses | Passwords and keys |

[docs/SECURITY.md](docs/SECURITY.md) describes how this works and where it ends.

## Build

You need [Rust](https://rustup.rs) and a C compiler. `rustup` fetches the right version by itself.

```sh
cargo run
cargo test --workspace
python tools/check.py
```

The server then runs on port 7070 and keeps its data in `data`.

| Folder | What is in it |
| --- | --- |
| `crates/keys` | Passwords, keys and encryption |
| `crates/talk` | What server and library say to each other |
| `crates/server` | The server with the web page |
| `crates/web` | The keys for the web page, as WebAssembly |
| `crates/client` | `vibesync`, the library for the apps |
| `crates/folder` | `vibesync-folder`, keeps a folder of files in sync |

## License

[AGPL-3.0](LICENSE). The font is [Inter](licenses/Inter-OFL.txt). The image contains the licenses of all libraries in `/Licenses.txt`.

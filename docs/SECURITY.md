# How VibeSync protects your data

Please report a hole [privately on GitHub](https://github.com/Henny263462/vibesync/security/advisories/new).

## Keys

- **Password.** Argon2id with 64 MB makes two keys of it on your device. One proves to the server who you are, the other one opens your personal key. The server only stores a hash of the first one
- **Personal key.** An X25519 key pair for each account. The server keeps the secret half, locked twice: with the password and with the rescue key
- **Space key.** Every notebook or list has its own key. For each member it is encrypted from the owner to that person, so the server can neither read nor replace it
- **Contents.** XChaCha20-Poly1305. Every piece is bound to its space, its document and the generation of the key, so the server cannot move it somewhere else

## Sharing

- If you invite somebody by address, you get their key from the server. The app remembers it and refuses another one later. Compare the fingerprints if you want to be sure about the first time as well
- A link carries its secret behind the `#`. Browsers do not send that part to the server
- Every member has a proof that somebody with the key let them in. If the server invents a member, the next new key does not go to them
- If you remove somebody, the space gets a new key. They keep what they have already loaded, but get nothing new
- If somebody leaves by themselves, the key stays the same. The server gives them nothing more. Remove them instead if you do not trust the server either

## What the server can still do

- See addresses, names, sizes, times, IP addresses and who shares with whom
- Delete data, hold it back or show an older state. Devices upload again what they still have
- On a new device, show a wrong owner for a space that somebody else shares with you. The app compares this with what it knows, but a new device knows nothing yet. The fingerprint tells you

## The web page

The web page uses the same encryption, but the server delivers its code. Whoever controls the server could deliver a different page and catch your password. The apps do not have this weakness. If you do not trust the server, create your account in the app and do not sign in on the web page.

## On your device

The app stores its data unencrypted, like the notes themselves. On Windows, the key of your account is protected with your Windows account.

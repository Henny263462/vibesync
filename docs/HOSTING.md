# Host VibeSync yourself

You need a machine with Docker and, for access from outside, a domain. VibeSync needs about 50 MB of memory when it is idle, and up to 300 MB more while many large files arrive.

## Start

```sh
curl -O https://raw.githubusercontent.com/Henny263462/vibesync/main/docker-compose.yml
docker compose up -d
docker compose logs vibesync
```

Look for `setup code` in the log. Open the address of the server, enter the code and create the admin account. The code works once.

Without Docker, build it with `cargo build --release` and start `target/release/vibesync-server`.

## HTTPS

VibeSync speaks plain HTTP on port 7070. Put a reverse proxy with a certificate in front of it. Browsers only allow the encryption in the web page over HTTPS or on `localhost`.

With [Caddy](https://caddyserver.com) this is enough:

```
sync.example.com {
    reverse_proxy 127.0.0.1:7070 {
        header_up X-Real-IP {remote_host}
    }
}
```

The proxy must let WebSockets through at `/api/live`, and bodies up to 70 MB.

VibeSync counts wrong passwords per IP address. Behind a proxy, all requests seem to come from the proxy. Tell VibeSync which header holds the real address, here `VIBESYNC_TRUST_HEADER=x-real-ip`. Only do this if the proxy always sets the header itself, otherwise anyone can invent an address.

## Settings

| Variable | Meaning | Default |
| --- | --- | --- |
| `VIBESYNC_DATA` | Folder for all data | `/data` in the image, else `data` |
| `VIBESYNC_LISTEN` | Address and port | `0.0.0.0:7070` |
| `VIBESYNC_TRUST_HEADER` | Header with the real IP address | none |

Everything else is on the page "Server" of the web page:

- **Who can sign up:** everyone, on request, only with an invitation, or nobody
- **Storage per account.** You can change it for single accounts under "People"
- **E-mail** with [Resend](https://resend.com) or any SMTP server. There is a button for a test mail. Without e-mail you send invitations as links, and addresses are not confirmed

## Backups

VibeSync saves its database every day to `/data/backups` and keeps the last seven days. You can also download it from the page "Server". The large files are in `/data/blobs` and are not part of it, so copy the whole folder `/data` to another machine now and then. Copy `backups` and `blobs`, not the open `vibesync.db`.

To restore:

1. Stop VibeSync
2. Delete `vibesync.db`, `vibesync.db-wal` and `vibesync.db-shm`
3. Copy a file from `backups` to `vibesync.db`. The user with the number 65532 must be able to write to it
4. Start VibeSync

The devices notice this and upload what is missing by themselves.

Keep `server.key` too. It protects the stored password for e-mail.

## Update

```sh
docker compose pull
docker compose up -d
```

`latest` is the newest release, `dev` the newest state of the code. Older versions cannot read the data of newer ones, so make a backup first.

## When you use a folder instead of a volume

The server does not run as root but as user 65532. Give it the folder: `chown 65532:65532 /path/to/folder`.

# How the app and the host talk

Version 1. The types are in `host/src/protocol.rs` and `app/shared/src/commonMain/kotlin/Protocol.kt`. Change both together, and raise the version if an older app would misunderstand the result.

The host listens on `127.0.0.1:7717`, and with `--tailscale` on its Tailscale address too. It speaks plain HTTP and relies on Tailscale, or on `tailscale serve`, for encryption.

## Requests

Everything except pairing needs `Authorization: Bearer TOKEN`. Failures are `{"code", "detail"}`.

| Request | Body | Reply |
|---|---|---|
| `POST /v1/pair` | `{"code", "name"}` | `{"device", "token", "host"}` |
| `POST /v1/files?name=&sha256=` | The file, at most 100 MB | `{"id", "name", "size"}` |
| `GET /v1/screen` | | Size, windows, named controls and a PNG picture |
| `POST /v1/screen/summary` | | The same, with Claude's description |
| `GET /v1/live` | | WebSocket, described below |

A pairing code works once, for 10 minutes. Ten wrong guesses cancel every open code. The host keeps only hashes of codes and tokens.

## The live connection

Both sides send JSON objects with a `type`. The app must send `hello` with its token within 10 seconds, and gets `welcome` with every session.

| From the app | Meaning |
|---|---|
| `start` | Start a session. `id` is chosen by the app and becomes the session's id |
| `send` | Another message in a session |
| `answer` | Answer an approval or question: `once`, `session` or `deny` |
| `open` | Send the events of a session after number `after` |
| `stop`, `remove` | Stop or delete a session |
| `browse`, `devices`, `revoke` | List folders, list paired devices, remove a device |

| From the host | Meaning |
|---|---|
| `received` | The message with this `id` was handled |
| `session`, `removed` | A session changed or is gone |
| `event`, `events` | Something happened in a session |
| `trust` | The folder has its own Claude settings. Send `start` again with `trust` set to true or false |
| `folder`, `devices` | Answers to `browse` and `devices` |
| `problem` | Something failed. `not_paired` means this device must pair again |
| `beat` | Sent every 20 seconds, so a dead connection is noticed |

## Losing the connection

- The app keeps `start`, `send` and `answer` messages until it gets `received` or `problem` with the same id, and sends them again after reconnecting. The host handles each id once.
- Every event has a number. After reconnecting, the app asks for what came after the last one it has. A live event can also be in that answer, so events the app already has are ignored.

## Events

`user`, `text`, `tool`, `result`, `approval`, `question`, `answered`, `finished`, `error` and `interrupted`. Very long texts are cut, and say how much is missing. An `approval` carries exactly what "allow for this task" would allow, in `session_rule` or `app`. The host gives Claude no more than that, and never saves it for later sessions.

# API Routes

## GET /

Ping for health check.

### Returns

```JSON
{
    "success": true,
    "response": timestamp
}
```

## GET /session

Read-only. Returns the session the JWT's user hosts, with the current access code (rotates every minute).

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": {
        "sessionName": String,
        "sessionId": String,
        "accessCode": String (6 digits),
        "codeExpiresIn": Number (seconds until the next code),
        "forcedCodeRotations": Number (how often too many wrong codes replaced the code)
    }
}
```

## POST /session

Creates a new session. Max 10 per client IP per hour, then `429` with `Retry-After`.

### Returns

```JSON
{
    "success": true,
    "response": {
        "sessionName": String,
        "sessionId": String,
        "accessCode": String,
        "codeExpiresIn": Number,
        "jwt": String
    }
}
```

## GET /idForName/:session_name

Get sessionId for sessionName (case-insensitive).

### Returns

```JSON
{
    "success": true,
    "response": {
        "sessionId": String
    }
}
```

## GET /session/:sessionId

Returns session metadata.

### Returns

```JSON
{
    "success": true,
    "response": {
        "sessionName": String
    }
}
```

## GET /access/:sessionId

Join a session. The current and the previous minute's code are accepted.
`401` for a wrong code; `429` with `Retry-After` after 5 wrong codes per IP per minute.
20 wrong codes per session within 10 minutes replace the code.

### Headers

`Authorization: <6-digit access code>` (spaces are ignored)

### Returns

```JSON
{
    "success": true,
    "response": {
        "jwt": String
    }
}
```

## POST /session/:sessionId/code

Host only. Replaces the access code immediately.

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": {
        "accessCode": String,
        "codeExpiresIn": Number
    }
}
```

## POST /session/:sessionId/keepalive

Host or guest. Called every minute while the page is open: extends the session and returns a renewed JWT.

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": {
        "jwt": String
    }
}
```

## PUT /session/:sessionId

Host only. Renames the session: trimmed, 1–32 letters, digits, spaces or `-` (`400` otherwise);
`409` if another session uses the name (case-insensitive). The access code is not changed.

### Headers

`Authorization: Bearer <JWT>`

### Body

```JSON
{
    "name": String
}
```

### Returns

```JSON
{
    "success": true,
    "response": {
        "sessionName": String
    }
}
```
## DELETE /session/:sessionId

Host only. Permanently deletes a session and all its keys (files, users, file requests, transfer state, attempt counters).

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": <confirmation message>
}
```

## GET /files/:sessionId

Returns all files in a session.

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": [
        {
            "name": String,
            "size": Number,
            "is_owner": Boolean
        }
    ]
}
```

## POST /files/:sessionId

Add files to a session.

### Headers

`Authorization: Bearer <JWT>`

### Body

```JSON
[
    {
        "name": String,
        "size": Number
    }
]
```

### Returns

```JSON
{
    "success": true,
    "response": <confirmation message>
}
```

## GET /files/:sessionId/:filename

Get file metadata.

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": {
        "name": String,
        "size": Number,
        "is_owner": Boolean
    }
}
```

## DELETE /files/:sessionId/:filename

Only possible, if the JWT indicates the user is the owner of the session or the file.

### Headers

`Authorization: Bearer <JWT>`

### Returns

```JSON
{
    "success": true,
    "response": <confirmation message>
}
```

# Transmittor

## GET /

Ping for health check.

### Returns

```JSON
{
    "success": true,
    "response": timestamp
}
```

## GET /session/:sessionId

Opens the transfer WebSocket. The `Origin` header must be one of `CORS_ORIGIN`. Messages are limited to about 260 KiB.

### Control messages (JSON text frames)

Client → server. Every message carries a valid JWT for this session; `data` is an object.

```JSON
{
    "jwt": String,
    "command": String,
    "data": Object
}
```

| Command | Sent by | `data` |
| --- | --- | --- |
| `register` | both, once per socket | `{}` |
| `request-file` | receiver | `{ "filename": String, "public_key": String (base64 raw P-256) }` |
| `accept` | sender | `{ "transfer_id": String, "public_key": String, "size": Number, "chunks": Number }` |
| `ack` | receiver, per stored chunk | `{ "transfer_id": String, "index": Number }` |
| `complete` | receiver, after the last chunk | `{ "transfer_id": String }` |
| `cancel` | either side | `{ "transfer_id": String, "reason": String }` |

Server → client:

```JSON
{
    "command": String,
    "transfer_id": String | null,
    "data": Object
}
```

| Command | Sent to | `data` |
| --- | --- | --- |
| `registered` | the socket that registered | `{}` |
| `transfer-started` | receiver | `{ "filename": String }` (gives the request its `transfer_id`) |
| `file-requested` | sender (the file owner's newest socket in the session) | `{ "filename": String, "public_key": String }` |
| `file-accepted` | receiver | `{ "public_key": String, "size": Number, "chunks": Number, "chunk_size": Number }` |
| `ack` | sender | `{ "index": Number }` |
| `complete` | sender | `{}` |
| `transfer-failed` | either side | `{ "reason": String, "filename": String (only without transfer_id) }` |
| `error` | the socket that sent an invalid message | `{ "message": String }` |

### Chunks (binary frames)

Sent by the sender after `accept`, forwarded unchanged to the receiver:

```
[16 bytes transfer id (UUID)] [4 bytes chunk index, big-endian] [12 bytes IV] [AES-GCM ciphertext + 16-byte tag]
```

Chunks hold 256 KiB of plaintext (the last one may be shorter; an empty file is one empty chunk). The server only
accepts chunks from the transfer's sender, with an index below `chunks`.

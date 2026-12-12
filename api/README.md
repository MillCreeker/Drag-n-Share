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

Connects to a websocket.
Based on the `command`, a different function is being executed.

The `data` parameter is an object that depends on the `command`.

### Request

Requires a valid JWT of a user who joined the session.
The `data` attribute has to be stringified.

#### Body

```JSON
{
    "jwt": String,
    "command": String,
    "data": String,
}
```

#### Returns

```JSON
{
    "success": Boolean,
    "response": String,
}
```

### Commands - Request

#### register

```JSON
"data": {}
```

#### request-file

```JSON
"data": {
    "public_key": String,
    "filename": String
}
```

#### acknowledge-file-request

```JSON
"data": {
    "request_id": String,
    "public_key": String,
    "amount_of_chunks": Number,
    "filename": String,
}
```

#### ready-for-file-transfer

```JSON
"data": {
    "request_id": String,
}
```

#### add-chunk

```JSON
"data": {
    "request_id": String,
    "is_last_chunk": Boolean,
    "chunk_nr": Number,
    "chunk": String,
    "iv": String
}
```

#### receive-chunk

```JSON
"data": {
    "request_id": String,
    "chunk_nr": Number,
}
```

### Messages

Messages send from the websocket indipendently.

### Sends

```JSON
{   
    "request_id": String,
    "command": String,
    "data": Object,
}
```

### Commands - Messages

#### acknowledge-file-request

```JSON
"data": {
    "public_key": String,
    "filename": String,
}
```

#### prepare-for-file-transfer

```JSON
"data": {
    "public_key": String,
    "filename": String,
    "amount_of_chunks": Number
}
```

#### send-next-chunk

```JSON
"data": {
    "chunk_nr": Number
}
```

#### add-chunk

```JSON
"data": {
    "is_last_chunk": Boolean,
    "chunk_nr": Number,
    "chunk": String,
    "iv": String
}
```

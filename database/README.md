# Data Model

## HASH session:\<session.id\>

Session data.

### Data Structure

```JSON
{
    "name": String,
    "code.secret": String (the current access code is derived from it and the current minute),
    "host.id": String (user id of the host),
    "code.forced.rotations": Number (optional; how often too many wrong codes replaced the secret)
}
```

## session:\<lowercase session.name\>

Link of session name to session id. Lowercase, so names match case-insensitively.
Names are at most 32 characters, so they never collide with a `session:<session.id>` key.

## SET users:\<session.id\>

User ids (from JWTs) of the host and all guests who joined. Used to delete their file requests with the session.

### Data Structure

`<session.id>`

## SET files:\<session.id\>

List of files in a session.

### Data Structure

`<filename>`

## HASH files:\<session.id\>:\<filename\>

File metadata.

### Data Structure

```JSON
{
    "name": String,
    "size": Number,
    "owner.id": String (from JWT)
}
```

## rate.sessions:\<ip\>

Number of sessions created from an IP in the current hour (fixed window, max 10).

### Data Structure

`<Nr of sessions>`

## access.attempts:\<session.id\>:\<ip\>

Wrong access codes from an IP for a session in the current minute (max 5, then 429).

### Data Structure

`<Nr of attempts>`

## access.fails:\<session.id\>

Wrong access codes for a session from all IPs in the current 10 minutes. At 20 the code secret is replaced.

### Data Structure

`<Nr of attempts>`

---

---

---

## SET file.reqs:\<session.id\>

List of all file requests in a session.

### Data Structure

`<filename>`

## SET file.reqs:\<session.id\>:\<filename\>

List of users requesting a particular file.

### Data Structure

`<user.id>`

## file.req:\<session.id\>:\<filename\>:\<user.id\>

Public key of user requesting file.

### Data Structure

`<public.key>`

## SET file.req.users:\<request.id\>

List of users as part of a file request.
Will be validated using JWT.

### Data Structure

`<user.id>`

## SET file.reqs.sender:\<user.id\>

List of file requestes a user is a sender in.

### Data Structure

`<request.id>`

## SET file.reqs.receiver:\<user.id\>

List of file requestes a user is a receiver in.

### Data Structure

`<request.id>`

## HASH file.req.prep:\<request.id\>

Data for preparing file request.

### Data Structure

```JSON
{
    "filename": String,
    "public.key": String,
    "amount.of.chunks": Number
}
```

---

---

## chunk.curr:\<request.id\>

Current chunk that is being handled.

### Data Structure

`<chunk.nr>`

## chunk.req:\<request.id\>

Currently requested chunk from sender.

### Data Structure

`<chunk.nr>`

## chunk.sent:\<request.id\>

Currently sent chunk to receiver.

### Data Structure

`<chunk.nr>`

## chunk:\<request.id\>

Current chunk data.
Data includes (in order) _chunk.nr_, _IV_, _chunk_.

### Data Structure

`<chunk.nr>@<iv>@<chunk>`

## chunk.is.last:\<request.id\>

Indicates if the currently handled chunk is the last one.

### Data Structure

`<Boolean>`

// File transfer over the transmittor WebSocket.
//
// Control messages are JSON text frames; chunks are binary frames:
//   [16 bytes transfer id] [4 bytes chunk index, big-endian] [12 bytes IV] [AES-GCM ciphertext]
// The sender keeps up to WINDOW chunks in flight and sends the next one for every ack, so the
// transfer runs at the speed of the slower connection without buffering the whole file anywhere.
//
// Keys only live in memory: each transfer uses a fresh ECDH key pair whose private key can't be
// exported, and the AES key derived from it is dropped when the transfer ends. Nothing is written
// to cookies or other storage.

import { useSessionJwt, currentSessionId } from '~/utils/session';
import { fileKey } from '~/utils/api';
import { getFile, storeBlob, getEntriesWithPrefix, deleteEntriesWithPrefix, downloadBlob } from '~/utils/utils';

/** Plaintext bytes per chunk. Must match CHUNK_SIZE in api/src/transmittor.rs. */
export const CHUNK_SIZE = 256 * 1024;
/** Chunks in flight per transfer (4 MiB). */
const WINDOW = 16;
const HEADER_SIZE = 16 + 4 + 12;
const KEY_INFO = new TextEncoder().encode('drag-n-share chunk key v1');

/** filename → { keyPair } while waiting for the server to assign a transfer id. */
const pendingRequests = new Map();
/** transferId → state of a download. */
const incoming = new Map();
/** transferId → state of an upload. */
const outgoing = new Map();

let progressListener = () => { };

/**
 * Registers the callback for download progress:
 * `({ filename, received, total, done, error })`.
 */
export function trnsOnProgress(listener) {
    progressListener = listener;
}

function sendControl(socket, command, data = {}) {
    if (socket?.readyState !== WebSocket.OPEN) return;
    socket.send(JSON.stringify({
        jwt: useSessionJwt(currentSessionId()).value,
        command,
        data,
    }));
}

export function trnsRegister(socket) {
    socket.binaryType = 'arraybuffer';
    sendControl(socket, 'register');
}

export function trnsIsDownloading(filename) {
    if (pendingRequests.has(filename)) return true;
    for (const transfer of incoming.values()) {
        if (transfer.filename === filename) return true;
    }
    return false;
}

export async function trnsRequestFile(socket, filename) {
    if (trnsIsDownloading(filename)) return;
    if (socket?.readyState !== WebSocket.OPEN) {
        progressListener({ filename, error: 'Not connected. Try again in a moment.' });
        return;
    }

    const keyPair = await generateKeyPair();
    pendingRequests.set(filename, { keyPair });
    progressListener({ filename, received: 0, total: 0 });

    sendControl(socket, 'request-file', {
        filename,
        public_key: await exportPublicKey(keyPair.publicKey),
    });
}

/** Handles a message from the transmittor (text or binary). */
export async function trnsHandleMessage(socket, data) {
    if (data instanceof ArrayBuffer) {
        await handleChunk(socket, data);
        return;
    }

    const message = JSON.parse(data);
    const transferId = message.transfer_id;
    const payload = message.data || {};

    switch (message.command) {
        case 'registered':
            break;
        case 'transfer-started':
            handleTransferStarted(transferId, payload);
            break;
        case 'file-requested':
            await handleFileRequested(socket, transferId, payload);
            break;
        case 'file-accepted':
            await handleFileAccepted(socket, transferId, payload);
            break;
        case 'ack':
            handleAck(socket, transferId, payload);
            break;
        case 'complete':
            outgoing.delete(transferId);
            break;
        case 'transfer-failed':
            await handleTransferFailed(transferId, payload);
            break;
        case 'error':
            console.error('Transmittor error:', payload.message);
            break;
        default:
            console.error('Unknown command:', message.command);
            break;
    }
}

/** Fails all running transfers, e.g. after the socket closed. */
export async function trnsReset() {
    for (const filename of pendingRequests.keys()) {
        progressListener({ filename, error: 'Connection lost.' });
    }
    pendingRequests.clear();
    for (const [transferId, transfer] of incoming) {
        transfer.failed = true;
        transfer.markReady();
        progressListener({ filename: transfer.filename, error: 'Connection lost.' });
        await deleteEntriesWithPrefix(transfer.storagePrefix);
        incoming.delete(transferId);
    }
    outgoing.clear();
}

// ---------------------------------------------------------------------------------------------
// Receiver
// ---------------------------------------------------------------------------------------------

function handleTransferStarted(transferId, { filename }) {
    const pending = pendingRequests.get(filename);
    if (!pending) return;
    pendingRequests.delete(filename);

    let markReady;
    const ready = new Promise((resolve) => { markReady = resolve; });
    incoming.set(transferId, {
        filename,
        keyPair: pending.keyPair,
        key: null,
        // Chunks can arrive while the key is still being derived; they wait for this.
        ready,
        markReady,
        total: 0,
        stored: 0,
        failed: false,
        storagePrefix: `${currentSessionId()}/.recv/${transferId}/`,
        // Chunks kept in memory once IndexedDB refused to store more (quota, private mode).
        memoryParts: null,
    });
}

async function handleFileAccepted(socket, transferId, { public_key, size, chunks, chunk_size }) {
    const transfer = incoming.get(transferId);
    if (!transfer) return;

    if (chunk_size !== CHUNK_SIZE || chunks !== Math.max(1, Math.ceil(size / CHUNK_SIZE))) {
        await failIncoming(socket, transferId, 'Unexpected file size.');
        return;
    }

    try {
        transfer.key = await deriveTransferKey(transfer.keyPair.privateKey, public_key, transferId);
    } catch (error) {
        console.error(error);
        await failIncoming(socket, transferId, 'Key exchange failed.');
        return;
    }
    transfer.keyPair = null;
    transfer.total = chunks;
    transfer.size = size;
    transfer.markReady();
    progressListener({ filename: transfer.filename, received: 0, total: chunks });
}

async function handleChunk(socket, buffer) {
    if (buffer.byteLength < HEADER_SIZE) return;
    const bytes = new Uint8Array(buffer);
    const transferId = bytesToUuid(bytes.subarray(0, 16));
    const transfer = incoming.get(transferId);
    if (!transfer) return;
    await transfer.ready;
    if (transfer.failed) return;

    const index = new DataView(buffer).getUint32(16);
    const iv = bytes.subarray(20, HEADER_SIZE);
    const ciphertext = bytes.subarray(HEADER_SIZE);

    let plaintext;
    try {
        plaintext = await crypto.subtle.decrypt(
            { name: 'AES-GCM', iv, additionalData: chunkAad(bytes.subarray(0, 20), transfer.total) },
            transfer.key,
            ciphertext
        );
    } catch (error) {
        await failIncoming(socket, transferId, 'A chunk could not be decrypted.');
        return;
    }

    if (transfer.failed) return;
    const blob = new Blob([plaintext]);
    if (transfer.memoryParts) {
        transfer.memoryParts.set(index, blob);
    } else {
        try {
            await storeBlob(chunkId(transfer, index), blob);
        } catch (error) {
            console.warn('Storing the download in IndexedDB failed, keeping it in memory:', error);
            transfer.memoryParts = new Map([[index, blob]]);
        }
    }
    if (transfer.failed) return;

    transfer.stored++;
    sendControl(socket, 'ack', { transfer_id: transferId, index });
    progressListener({ filename: transfer.filename, received: transfer.stored, total: transfer.total });

    if (transfer.stored === transfer.total) {
        await finishIncoming(socket, transferId, transfer);
    }
}

function chunkId(transfer, index) {
    return `${transfer.storagePrefix}${String(index).padStart(10, '0')}`;
}

async function finishIncoming(socket, transferId, transfer) {
    incoming.delete(transferId);
    sendControl(socket, 'complete', { transfer_id: transferId });

    const parts = new Array(transfer.total);
    for (const { id, blob } of await getEntriesWithPrefix(transfer.storagePrefix)) {
        parts[Number(id.slice(transfer.storagePrefix.length))] = blob;
    }
    for (const [index, blob] of transfer.memoryParts || []) {
        parts[index] = blob;
    }
    const complete = Array.from(parts).every((part) => part instanceof Blob) && parts.length === transfer.total;
    const file = new Blob(complete ? parts : []);
    if (!complete || file.size !== transfer.size) {
        progressListener({ filename: transfer.filename, error: 'The download is incomplete.' });
    } else {
        downloadBlob(file, transfer.filename);
        progressListener({ filename: transfer.filename, received: transfer.total, total: transfer.total, done: true });
    }

    // The download keeps its own reference to the data; give the browser a moment before deleting.
    setTimeout(() => deleteEntriesWithPrefix(transfer.storagePrefix), 60 * 1000);
}

async function failIncoming(socket, transferId, reason) {
    const transfer = incoming.get(transferId);
    if (!transfer) return;
    transfer.failed = true;
    transfer.markReady();
    incoming.delete(transferId);
    sendControl(socket, 'cancel', { transfer_id: transferId, reason });
    progressListener({ filename: transfer.filename, error: reason });
    await deleteEntriesWithPrefix(transfer.storagePrefix);
}

async function handleTransferFailed(transferId, { filename, reason }) {
    if (!transferId) {
        // The request was refused before a transfer existed.
        pendingRequests.delete(filename);
        progressListener({ filename, error: reason });
        return;
    }

    outgoing.delete(transferId);

    const transfer = incoming.get(transferId);
    if (transfer) {
        transfer.failed = true;
        transfer.markReady();
        incoming.delete(transferId);
        progressListener({ filename: transfer.filename, error: reason });
        await deleteEntriesWithPrefix(transfer.storagePrefix);
    }
}

// ---------------------------------------------------------------------------------------------
// Sender
// ---------------------------------------------------------------------------------------------

async function handleFileRequested(socket, transferId, { filename, public_key }) {
    let file;
    try {
        file = await getFile(fileKey(currentSessionId(), filename));
    } catch (error) {
        console.error(error);
        sendControl(socket, 'cancel', {
            transfer_id: transferId,
            reason: 'The file is no longer available on the sharing device.',
        });
        return;
    }

    let key;
    let publicKey;
    try {
        const keyPair = await generateKeyPair();
        key = await deriveTransferKey(keyPair.privateKey, public_key, transferId);
        publicKey = await exportPublicKey(keyPair.publicKey);
    } catch (error) {
        console.error(error);
        sendControl(socket, 'cancel', { transfer_id: transferId, reason: 'Key exchange failed.' });
        return;
    }

    const chunks = Math.max(1, Math.ceil(file.size / CHUNK_SIZE));
    outgoing.set(transferId, {
        file,
        key,
        chunks,
        next: 0,
        inFlight: 0,
        idBytes: uuidToBytes(transferId),
    });

    sendControl(socket, 'accept', {
        transfer_id: transferId,
        public_key: publicKey,
        size: file.size,
        chunks,
    });

    pump(socket, transferId);
}

function handleAck(socket, transferId) {
    const transfer = outgoing.get(transferId);
    if (!transfer) return;
    transfer.inFlight--;
    pump(socket, transferId);
}

function pump(socket, transferId) {
    const transfer = outgoing.get(transferId);
    while (transfer && transfer.inFlight < WINDOW && transfer.next < transfer.chunks) {
        const index = transfer.next++;
        transfer.inFlight++;
        sendChunk(socket, transferId, transfer, index).catch((error) => {
            console.error(error);
            outgoing.delete(transferId);
            sendControl(socket, 'cancel', { transfer_id: transferId, reason: 'The sending device failed to read the file.' });
        });
    }
}

async function sendChunk(socket, transferId, transfer, index) {
    const start = index * CHUNK_SIZE;
    const plaintext = await transfer.file.slice(start, start + CHUNK_SIZE).arrayBuffer();

    const header = new Uint8Array(HEADER_SIZE);
    header.set(transfer.idBytes, 0);
    new DataView(header.buffer).setUint32(16, index);
    const iv = crypto.getRandomValues(new Uint8Array(12));
    header.set(iv, 20);

    const ciphertext = await crypto.subtle.encrypt(
        { name: 'AES-GCM', iv, additionalData: chunkAad(header.subarray(0, 20), transfer.chunks) },
        transfer.key,
        plaintext
    );

    if (!outgoing.has(transferId) || socket.readyState !== WebSocket.OPEN) return;

    const frame = new Uint8Array(HEADER_SIZE + ciphertext.byteLength);
    frame.set(header, 0);
    frame.set(new Uint8Array(ciphertext), HEADER_SIZE);
    socket.send(frame);
}

// ---------------------------------------------------------------------------------------------
// Crypto helpers
// ---------------------------------------------------------------------------------------------

function generateKeyPair() {
    // The private key is not extractable: it can't be read out of the browser's crypto engine.
    return crypto.subtle.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, false, ['deriveBits']);
}

async function exportPublicKey(publicKey) {
    return bytesToBase64(new Uint8Array(await crypto.subtle.exportKey('raw', publicKey)));
}

/** ECDH → HKDF-SHA-256 (salt: transfer id) → non-extractable AES-GCM-256 key. */
async function deriveTransferKey(privateKey, peerPublicKeyBase64, transferId) {
    const peerPublicKey = await crypto.subtle.importKey(
        'raw',
        base64ToBytes(peerPublicKeyBase64),
        { name: 'ECDH', namedCurve: 'P-256' },
        false,
        []
    );
    const sharedBits = await crypto.subtle.deriveBits({ name: 'ECDH', public: peerPublicKey }, privateKey, 256);
    const hkdfKey = await crypto.subtle.importKey('raw', sharedBits, 'HKDF', false, ['deriveKey']);
    return crypto.subtle.deriveKey(
        { name: 'HKDF', hash: 'SHA-256', salt: new TextEncoder().encode(transferId), info: KEY_INFO },
        hkdfKey,
        { name: 'AES-GCM', length: 256 },
        false,
        ['encrypt', 'decrypt']
    );
}

/** Binds each chunk to its transfer, position and the total chunk count. */
function chunkAad(idAndIndex, totalChunks) {
    const aad = new Uint8Array(24);
    aad.set(idAndIndex, 0);
    new DataView(aad.buffer).setUint32(20, totalChunks);
    return aad;
}

function uuidToBytes(uuid) {
    const hex = uuid.replace(/-/g, '');
    const bytes = new Uint8Array(16);
    for (let i = 0; i < 16; i++) {
        bytes[i] = parseInt(hex.substr(i * 2, 2), 16);
    }
    return bytes;
}

function bytesToUuid(bytes) {
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function bytesToBase64(bytes) {
    let binary = '';
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return btoa(binary);
}

function base64ToBytes(base64) {
    const binary = atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes;
}

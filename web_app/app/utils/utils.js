/** Wraps the browser's file list for upload: metadata for the API plus the File itself. */
export async function convertFiles(files) {
    return Array.from(files, (file) => ({
        name: file.name,
        size: file.size,
        data: file,
    }));
}

/** Starts a download of `blob` as `filename`. */
export function downloadBlob(blob, filename) {
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = filename;
    document.body.appendChild(link);
    link.click();
    document.body.removeChild(link);
    // Revoking right away can cancel the download in some browsers.
    setTimeout(() => URL.revokeObjectURL(url), 60 * 1000);
}

// IndexedDB 'files' store, keyed by `id`:
// - `<sessionId>/<filename>`: { id, blob } – a file this browser shares (the original File)
// - `<sessionId>/.recv/<transferId>/<chunk index>`: { id, blob } – received chunks of a download

let dbPromise;

/**
 * Files shared from this tab, by IndexedDB id. A File from a file picker or drop only references
 * the file on disk, so this costs no memory, and it keeps sharing working when IndexedDB is full
 * or unavailable (e.g. private browsing). IndexedDB is the fallback after a page reload.
 */
const sharedFiles = new Map();

function openDatabase() {
    dbPromise ??= new Promise((resolve, reject) => {
        const request = window.indexedDB.open('fileStorage', 1);
        request.onerror = (event) => {
            dbPromise = undefined;
            reject(event.target.error);
        };
        request.onsuccess = (event) => resolve(event.target.result);
        request.onupgradeneeded = (event) => {
            event.target.result.createObjectStore('files', { keyPath: 'id' });
        };
    });
    return dbPromise;
}

/** Runs `fn(store)` in a transaction and resolves with its request's result once committed. */
async function withStore(mode, fn) {
    const db = await openDatabase();
    return new Promise((resolve, reject) => {
        const transaction = db.transaction(['files'], mode);
        const request = fn(transaction.objectStore('files'));
        transaction.oncomplete = () => resolve(request?.result);
        transaction.onerror = () => reject(transaction.error);
        transaction.onabort = () => reject(transaction.error);
    });
}

function prefixRange(prefix) {
    return IDBKeyRange.bound(prefix, `${prefix}￿`);
}

export function storeBlob(id, blob) {
    return withStore('readwrite', (store) => store.put({ id, blob }));
}

/** Stores a shared file (a File or Blob). The bytes are kept as they are, without encoding. */
export async function storeFile(id, file) {
    sharedFiles.set(id, file);
    try {
        await storeBlob(id, file);
    } catch (error) {
        // Still shareable while this tab is open.
        console.warn(`Could not keep ${id} for after a reload:`, error);
    }
}

/** Returns a shared file as a Blob, so it can be read in slices. */
export async function getFile(id) {
    if (sharedFiles.has(id)) return sharedFiles.get(id);
    const record = await withStore('readonly', (store) => store.get(id));
    if (!(record?.blob instanceof Blob)) {
        throw new Error(`File with ID ${id} not found`);
    }
    return record.blob;
}

/** All entries `{ id, blob }` whose id starts with `prefix`, in id order. */
export function getEntriesWithPrefix(prefix) {
    return withStore('readonly', (store) => store.getAll(prefixRange(prefix)));
}

export function deleteEntry(id) {
    sharedFiles.delete(id);
    return withStore('readwrite', (store) => store.delete(id));
}

/** Deletes all stored entries whose id starts with `prefix` (e.g. all files of a session). */
export function deleteEntriesWithPrefix(prefix) {
    for (const id of sharedFiles.keys()) {
        if (id.startsWith(prefix)) sharedFiles.delete(id);
    }
    return withStore('readwrite', (store) => store.delete(prefixRange(prefix))).catch((error) => {
        console.error(error);
    });
}

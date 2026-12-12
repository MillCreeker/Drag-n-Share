// JWTs are stored per session (cookie `jwt-<sessionId>`), so a second tab or session in the same
// browser doesn't overwrite or wipe another one (A-2). `host-session` remembers the session this
// browser hosts, so the home page can send a returning host back to it.

const cookieOptions = { maxAge: 60 * 60 * 24, sameSite: 'strict', path: '/' };

export function useSessionJwt(sessionId) {
    return useCookie(`jwt-${sessionId}`, cookieOptions);
}

export function useHostSession() {
    return useCookie('host-session', cookieOptions);
}

export function authHeader(sessionId) {
    return { Authorization: `Bearer ${useSessionJwt(sessionId).value}` };
}

export function forgetSession(sessionId) {
    useSessionJwt(sessionId).value = null;
    const hostSession = useHostSession();
    if (hostSession.value === sessionId) {
        hostSession.value = null;
    }
}

/** Session id of the current page (`/<sessionId>`), for code that runs outside a component. */
export function currentSessionId() {
    return window.location.pathname.split('/')[1];
}

/** Parses the API's error body (a JSON string) into `{ status, message, retryAfter }`. */
export function apiError(error) {
    let message = '';
    try {
        const body = typeof error.data === 'string' ? JSON.parse(error.data) : error.data;
        message = body?.message || body?.response?.message || '';
    } catch (_) { }
    const retryAfter = Number(error.response?.headers?.get('retry-after')) || 0;
    return { status: error.status || error.statusCode || 0, message, retryAfter };
}

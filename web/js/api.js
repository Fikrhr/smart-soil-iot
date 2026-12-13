/* Lapisan efek samping: HTTP (fetch), sessionStorage, dan preferensi tema/live. */

import { LIVE_KEY, THEME_KEY } from "./constants.js";
import { friendlyErrorMessage } from "./pure.js";

const SESSION_TOKEN_KEY = "m2_token";
const SESSION_USER_KEY = "m2_user";

export function initPreferences() {
  let theme = null;
  let live = true;
  try {
    theme = window.localStorage.getItem(THEME_KEY);
    const rawLive = window.localStorage.getItem(LIVE_KEY);
    if (rawLive === "false") live = false;
  } catch (_) {
    /* localStorage bisa diblokir; tetap pakai tema terang & mode live aktif */
  }
  if (theme !== "dark" && theme !== "light") {
    theme = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark" : "light";
  }
  document.documentElement.dataset.theme = theme;
  return { theme, live };
}

export function readStoredSession() {
  try {
    const token = window.sessionStorage.getItem(SESSION_TOKEN_KEY) || "";
    const rawUser = window.sessionStorage.getItem(SESSION_USER_KEY);
    const user = rawUser ? JSON.parse(rawUser) : null;
    if (token && user && user.username && user.role) return { token, user };
  } catch (_) {
    /* abaikan jika sessionStorage diblokir */
  }
  return { token: "", user: null };
}

export function saveStoredSession(token, user) {
  try {
    if (token && user) {
      window.sessionStorage.setItem(SESSION_TOKEN_KEY, token);
      window.sessionStorage.setItem(SESSION_USER_KEY, JSON.stringify(user));
    } else {
      window.sessionStorage.removeItem(SESSION_TOKEN_KEY);
      window.sessionStorage.removeItem(SESSION_USER_KEY);
    }
  } catch (_) {
    /* abaikan jika sessionStorage diblokir */
  }
}

export async function fetchJson(url, allow404, authToken) {
  const headers = { Accept: "application/json" };
  if (authToken) headers.Authorization = "Bearer " + authToken;
  const response = await fetch(url, { headers: headers });
  if (allow404 && response.status === 404) return null;
  if (!response.ok) {
    let detail = "";
    try {
      const body = await response.json();
      if (body && (body.error || body.message)) detail = String(body.error || body.message);
    } catch (_) {
      /* balasan bukan JSON */
    }
    const userMessage = friendlyErrorMessage(response.status, detail);
    const err = new Error(userMessage);
    err.status = response.status;
    err.userMessage = userMessage;
    err.technicalDetail = (detail ? detail + " \u2014 " : "") + url + " (HTTP " + response.status + ")";
    throw err;
  }
  return response.json();
}

export async function postJson(url, payload, authToken) {
  const headers = { "Content-Type": "application/json", Accept: "application/json" };
  if (authToken) headers.Authorization = "Bearer " + authToken;
  const response = await fetch(url, {
    method: "POST",
    headers: headers,
    body: JSON.stringify(payload),
  });
  let body = {};
  try {
    body = await response.json();
  } catch (_) {
    /* balasan bukan JSON */
  }
  return { ok: response.ok, status: response.status, body: body };
}

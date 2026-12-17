// Signing in with Fluxer (https://fluxer.com): the half that needs the
// application's secret. The game signs in through the player's browser
// (OAuth2 with PKCE) and sends the code here; this asks Fluxer who it is,
// revokes Fluxer's tokens at once, and answers with a pass: the account and
// the game's key, signed with the list's pass key. Game servers check passes
// against that key's public half (built into sixm: larp-net's
// `fluxer::ISSUER`), so they need no secret.
//
// Both secrets come from the environment only (Vercel's project settings):
// SIXM_FLUXER_CLIENT_SECRET and SIXM_FLUXER_PASS_KEY (Ed25519, PKCS#8 DER in
// base64).

import { createPrivateKey, createPublicKey, sign } from "node:crypto";
import { signedBy } from "./listing.js";

/** FasterMP's Fluxer application (public). */
export const CLIENT_ID = "1581318667008737280";
/** Fluxer's public API (`endpoints.api_public` in https://fluxer.com/.well-known/fluxer). */
export const API = "https://fluxer.com/api";
/** Where the game listens for the browser: the redirect URIs registered on the application. */
export const REDIRECT_URIS = [53682, 53683, 53684].map((port) => `http://127.0.0.1:${port}/fluxer`);
/** How long a pass lets a player in (s). */
export const PASS_LASTS = 30 * 24 * 60 * 60;
/** What the game signs to show the pass is for its key. */
export const signedRequest = (key, code) => `sixm fluxer sign-in 1\n${key}\n${code}`;

const HEX64 = /^[0-9a-f]{64}$/;
const HEX128 = /^[0-9a-f]{128}$/;
const CODE = /^[\x21-\x7e]{1,512}$/;
const VERIFIER = /^[A-Za-z0-9._~-]{43,128}$/;
const SNOWFLAKE = /^\d{1,20}$/;
const AVATAR = /^[A-Za-z0-9_]{1,64}$/;

/** The application and pass key from the environment; null if either secret is missing. */
export function readFluxer(env = process.env) {
  const secret = (env.SIXM_FLUXER_CLIENT_SECRET || "").trim();
  const passKey = (env.SIXM_FLUXER_PASS_KEY || "").trim();
  if (!secret || !passKey) return null;
  let privateKey;
  try {
    privateKey = createPrivateKey({ key: Buffer.from(passKey, "base64"), format: "der", type: "pkcs8" });
    if (privateKey.asymmetricKeyType !== "ed25519") return null;
  } catch {
    return null;
  }
  const issuer = createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(12).toString("hex");
  const clientId = (env.SIXM_FLUXER_CLIENT_ID || "").trim() || CLIENT_ID;
  return { clientId, secret, privateKey, issuer };
}

/** The request's fields, or why it is refused. */
export function readRequest(body) {
  const { code, verifier, redirect_uri, key, signature } = body ?? {};
  if (typeof code !== "string" || !CODE.test(code)) return "no code";
  if (typeof verifier !== "string" || !VERIFIER.test(verifier)) return "no verifier";
  if (!REDIRECT_URIS.includes(redirect_uri)) return "not a redirect URI of this application";
  if (typeof key !== "string" || !HEX64.test(key)) return "no key";
  if (typeof signature !== "string" || !HEX128.test(signature)) return "no signature";
  if (!signedBy(key, signedRequest(key, code), signature)) return "not signed by its key";
  return { code, verifier, redirect_uri, key };
}

const clean = (v, most) =>
  typeof v === "string" && v.isWellFormed() ? v.replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, most) : "";

const form = (fields) => new URLSearchParams(fields).toString();
const timeout = () => AbortSignal.timeout(10_000);

/**
 * Asks Fluxer who signed in. Fluxer's tokens are revoked before this
 * returns. Resolves to { account } or { status, error }.
 */
export async function redeem(app, req, fetchImpl = fetch) {
  const post = (path, fields) =>
    fetchImpl(`${API}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded", Accept: "application/json" },
      body: form(fields),
      signal: timeout(),
    });
  let token;
  try {
    const r = await post("/v1/oauth2/token", {
      grant_type: "authorization_code",
      code: req.code,
      redirect_uri: req.redirect_uri,
      code_verifier: req.verifier,
      client_id: app.clientId,
      client_secret: app.secret,
    });
    const body = await r.json().catch(() => ({}));
    if (!r.ok) {
      if (body.error === "invalid_grant") return { status: 400, error: "The sign-in expired or was used already. Sign in again." };
      if (body.error === "invalid_client") return { status: 502, error: "The list's Fluxer application is not set up right." };
      return { status: 502, error: `Fluxer refused the sign-in (${r.status}).` };
    }
    if (typeof body.access_token !== "string") return { status: 502, error: "Fluxer's answer could not be read." };
    token = body;
  } catch {
    return { status: 504, error: "Fluxer could not be reached." };
  }

  let user = null;
  try {
    const r = await fetchImpl(`${API}/v1/oauth2/userinfo`, {
      headers: { Authorization: `Bearer ${token.access_token}`, Accept: "application/json" },
      signal: timeout(),
    });
    if (r.ok) user = await r.json().catch(() => null);
  } catch {}

  // The tokens are of no further use: revoking one revokes every token this
  // application has for the player.
  const refresh = typeof token.refresh_token === "string" ? token.refresh_token : null;
  try {
    await post("/v1/oauth2/token/revoke", {
      token: refresh ?? token.access_token,
      token_type_hint: refresh ? "refresh_token" : "access_token",
      client_id: app.clientId,
      client_secret: app.secret,
    });
  } catch {}

  if (!user) return { status: 502, error: "Fluxer would not say who signed in." };
  if (user.bot === true) return { status: 403, error: "A bot account can't sign in." };
  const id = typeof user.id === "string" ? user.id : "";
  const username = clean(user.username, 64);
  if (!SNOWFLAKE.test(id) || !username) return { status: 502, error: "Fluxer's answer could not be read." };
  const globalName = clean(user.global_name, 64);
  const avatar = typeof user.avatar === "string" && AVATAR.test(user.avatar) ? user.avatar : null;
  return { account: { id, username, global_name: globalName || null, avatar } };
}

/** A pass for `account` and the game holding `key`: { data, signature }. */
export function issuePass(app, account, key, now) {
  const data = JSON.stringify({ v: 1, account, key, issuer: app.issuer, issued: now, expires: now + PASS_LASTS });
  return { data, signature: sign(null, Buffer.from(data, "utf8"), app.privateKey).toString("hex") };
}

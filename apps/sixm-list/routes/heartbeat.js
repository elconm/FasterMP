// Portions ported from GotTwoApples (https://github.com/TideOPL/GotTwoApples), master/src, by TideOPL, GPL-3.0-or-later.
// POST /api/heartbeat: a sixm-server says it is up (or, with "gone", that it
// is going). Only a heartbeat signed by the listing's own key changes it.

import * as store from "../lib/store.js";
import { CLOCK_SLACK, KEEP_FOR, fromAddress, listingOf, signedBy } from "../lib/listing.js";
import { readBoundedBody, readLimits } from "../lib/limits.js";
import { iconBlocked } from "../lib/icons.js";
import { REFUSED, current, verdict } from "../lib/moderation.js";

const json = (status, body, extraHeaders = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json", "Cache-Control": "no-store", ...extraHeaders },
  });

export async function POST(request) {
  const limits = readLimits();
  const raw = await readBoundedBody(request, limits.maxBodyBytes);
  if (raw === null) return json(413, { error: "too big" });

  const ip = fromAddress(request, limits.trustedProxy);
  if (ip) {
    const rl = await store.takeToken("hb", ip, limits.heartbeatRatePerMin, limits.heartbeatBurst);
    if (!rl.ok) return json(429, { error: "too many heartbeat requests from this IP" }, { "Retry-After": String(rl.retryAfter) });
  }

  let beat;
  try {
    beat = JSON.parse(raw);
  } catch {
    return json(400, { error: "not JSON" });
  }
  if (typeof beat?.payload !== "string") return json(400, { error: "no payload" });
  let p;
  try {
    p = JSON.parse(beat.payload);
  } catch {
    return json(400, { error: "the payload is not JSON" });
  }
  if (p === null || typeof p !== "object" || Array.isArray(p)) {
    return json(400, { error: "the payload is not an object" });
  }
  if (!signedBy(p.key, beat.payload, beat.sig)) return json(401, { error: "not signed by its key" });
  const now = Math.floor(store.now() / 1000);
  if (!Number.isInteger(p.time) || Math.abs(now - p.time) > CLOCK_SLACK) return json(400, { error: "the time is off (check the server's clock)" });

  if (p.gone === true) {
    const rem = await store.remove(p.key, { beatTime: p.time });
    if (rem && !rem.ok && rem.reason === "old") return json(409, { error: "an old heartbeat" });
    if (rem && !rem.ok) return json(503, { error: "server list is at capacity" });
    return json(200, { ok: true, gone: true });
  }

  const before = await store.get(p.key);
  // A heartbeat seen before (or older) is not taken again.
  if (before && p.time <= before.time) return json(409, { error: "an old heartbeat" });
  if (before && now - before.seen < limits.beatMinInterval) {
    const retryAfter = Math.max(1, limits.beatMinInterval - (now - before.seen));
    return json(429, { error: `at most one heartbeat every ${limits.beatMinInterval} s` }, { "Retry-After": String(retryAfter) });
  }

  const listing = listingOf(p, ip);
  if (typeof listing === "string") return json(400, { error: listing });
  const entry = { ...listing, key: p.key, time: p.time, seen: now, since: before?.since ?? now };
  // Blocked by moderation.json: one plain answer whatever the rule, which an
  // old sixm-server already prints as "not listed: the list said 403 ...".
  // `ip` is not stored in the listing: the store keeps it apart as `ownerIp`.
  const ruled = verdict(current(), entry, ip);
  if (ruled.block) return json(403, { error: REFUSED });
  const put = await store.put(p.key, entry, KEEP_FOR, {
    ownerIp: ip,
    maxServers: limits.maxServers,
    maxServersPerIp: limits.maxServersPerIp,
    beatTime: p.time,
    nowSec: now,
    minInterval: limits.beatMinInterval,
  });
  if (!put.ok) {
    if (put.reason === "old") return json(409, { error: "an old heartbeat" });
    if (put.reason === "interval") {
      return json(429, { error: `at most one heartbeat every ${limits.beatMinInterval} s` }, { "Retry-After": String(put.retryAfter) });
    }
    if (put.reason === "ip") return json(429, { error: `at most ${limits.maxServersPerIp} active servers per IP` });
    return json(503, { error: `server list is at capacity (${limits.maxServers} servers)` });
  }
  // A server whose icon the list hasn't got is asked for it (POST /api/icon).
  // Older servers never read this, and send no icon to ask about. Nor is one
  // asked for that moderation.json blocks or a rule hides.
  const send = entry.icon && !iconBlocked(entry.icon) && ruled.set?.icon !== "" &&
    !(await store.hasIcon(entry.icon));
  return json(200, { ok: true, join: entry.join, keep_for: KEEP_FOR, ...(send ? { icon: "send" } : {}) });
}

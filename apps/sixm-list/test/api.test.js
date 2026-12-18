// node --test test/  (listings in memory)

import { test } from "node:test";
import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";

import { POST } from "../routes/heartbeat.js";
import { GET } from "../routes/servers.js";
import { listingOf } from "../lib/listing.js";

function server() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const key = publicKey.export({ format: "der", type: "spki" }).subarray(12).toString("hex");
  return { key, privateKey };
}

function beat(s, fields, time = Math.floor(Date.now() / 1000)) {
  const payload = JSON.stringify({ key: s.key, time, ...fields });
  const sig = sign(null, Buffer.from(payload), s.privateKey).toString("hex");
  return new Request("http://list/api/heartbeat", {
    method: "POST",
    headers: { "x-forwarded-for": "203.0.113.7" },
    body: JSON.stringify({ payload, sig }),
  });
}

const listing = { name: "Beach brawl", description: "fists only", tags: ["Fight", "eu"], port: 30120, players: ["a", "b"], max_players: 16, fingerprint: "ab".repeat(32), version: 6 };
const list = async () => (await (await GET()).json()).servers;

test("a signed heartbeat lists the server at the address it came from", async () => {
  const s = server();
  const r = await POST(beat(s, listing));
  assert.equal(r.status, 200, await r.clone().text());
  const got = (await list()).find((x) => x.key === s.key);
  assert.equal(got.join, "203.0.113.7:30120");
  assert.deepEqual(got.tags, ["fight", "eu"]);
  assert.deepEqual(got.players, ["a", "b"]);
});

test("a full server sorts by actual occupancy even when only some names are shown", async () => {
  const a = server(), b = server();
  const players = Array.from({ length: 300 }, (_, i) => "p" + i);
  const host = { ...listing, max_players: 300 };
  assert.equal((await POST(beat(a, { ...host, name: "A", players: players.slice(0, 256) }))).status, 200);
  assert.equal((await POST(beat(b, { ...host, name: "B", players: ["", null, ...players] }))).status, 200);
  const rows = (await list()).filter((s) => s.key === a.key || s.key === b.key);
  assert.deepEqual(rows.map((s) => s.key), [b.key, a.key]);
  assert.equal(rows[0].player_count, 300);
  assert.equal(rows[1].player_count, undefined);
  assert.deepEqual(rows[0].players, players.slice(0, 256));
});

test("a short roster's count is bounded by its names and capacity", async () => {
  const s = server();
  const players = Array.from({ length: 256 }, (_, i) => "p" + i);
  const body = { ...listing, max_players: 1024, player_count: 1024, players };
  assert.equal((await POST(beat(s, body))).status, 200);
  const row = (await list()).find((s2) => s2.key === s.key);
  assert.equal(row.player_count, 1024);
  assert.deepEqual(row.players, players);
  for (const [sent, want] of [[1, undefined], [17, 16], [8, 8], [1.5, undefined], ["8", undefined]]) {
    const host = server();
    assert.equal((await POST(beat(host, { ...listing, player_count: sent }))).status, 200);
    const got = (await list()).find((s2) => s2.key === host.key);
    assert.equal(got.player_count, want);
  }
});

test("a heartbeat payload must be a JSON object", async (t) => {
  const before = await list();
  for (const payload of ["null", "[]", "\"text\"", "42", "true", "false"]) {
    await t.test(payload, async () => {
      const r = await POST(new Request("http://list/api/heartbeat", {
        method: "POST",
        body: JSON.stringify({ payload, sig: "" }),
      }));
      assert.equal(r.status, 400);
      assert.deepEqual(await r.json(), { error: "the payload is not an object" });
    });
  }
  assert.deepEqual(await list(), before);
});

test("a heartbeat signed by another key is refused", async () => {
  const s = server();
  const other = server();
  const req = beat(other, listing);
  const body = JSON.parse(await req.text());
  const forged = JSON.parse(body.payload);
  forged.key = s.key;
  const r = await POST(new Request("http://list/api/heartbeat", { method: "POST", body: JSON.stringify({ payload: JSON.stringify(forged), sig: body.sig }) }));
  assert.equal(r.status, 401);
});

test("a replayed or too quick heartbeat is refused; gone removes it", async () => {
  const s = server();
  const t = Math.floor(Date.now() / 1000);
  assert.equal((await POST(beat(s, listing, t))).status, 200);
  assert.equal((await POST(beat(s, listing, t))).status, 409, "the same heartbeat again");
  assert.equal((await POST(beat(s, listing, t + 1))).status, 429, "within 10 s");
  assert.equal((await POST(beat(s, { gone: true }, t + 2))).status, 200);
  assert.equal((await list()).find((x) => x.key === s.key), undefined);
});

test("an address is a host name or an ip, so its join works", () => {
  const join = (address) => {
    const l = listingOf({ ...listing, address }, "203.0.113.7");
    return typeof l === "string" ? null : l.join;
  };
  assert.equal(join("abc.example.net"), "abc.example.net:30120");
  assert.equal(join("tunnel-1.example.net."), "tunnel-1.example.net.:30120");
  assert.equal(join("localhost"), "localhost:30120");
  assert.equal(join("203.0.113.10"), "203.0.113.10:30120");
  assert.equal(join("2001:db8::1"), "[2001:db8::1]:30120");
  assert.equal(join("::ffff:192.0.2.1"), "[::ffff:192.0.2.1]:30120");
  // Each of these was taken and listed with a join no game can reach.
  for (const bad of ["example.com:1234", "a:b", "...", "-", "-abc.example.net", "abc-.example.net", "a..b", `${"a".repeat(64)}.example.net`, "fe80::1%eth0"]) {
    assert.equal(join(bad), null, bad);
  }
});

test("a given address is used; a bad one or a missing fingerprint is refused", async () => {
  const s = server();
  assert.equal((await POST(beat(s, { ...listing, address: "abc.example.net" }))).status, 200);
  assert.equal((await list()).find((x) => x.key === s.key).join, "abc.example.net:30120");
  const t = server();
  assert.equal((await POST(beat(t, { ...listing, address: "<script>" }))).status, 400);
  assert.equal((await POST(beat(t, { ...listing, fingerprint: "nope" }))).status, 400);
  assert.equal((await POST(beat(t, listing, 1000))).status, 400, "an old clock");
});

test("cutting a long name never leaves half an emoji, which strict JSON readers refuse", async () => {
  const s = server();
  const body = {
    ...listing,
    name: "a".repeat(47) + "🚗",
    description: "fists\ud83d only " + "b".repeat(300),
    tags: ["c".repeat(19) + "🚗", "eu\udc97"],
    players: ["d".repeat(31) + "🚗", "e".repeat(30) + "🚗"],
  };
  assert.equal((await POST(beat(s, body))).status, 200);
  const got = (await list()).find((x) => x.key === s.key);
  for (const t of [got.name, got.description, ...got.tags, ...got.players]) assert.ok(t.isWellFormed(), JSON.stringify(t));
  assert.equal(got.name, "a".repeat(47));
  assert.equal(got.description, ("fists only " + "b".repeat(300)).slice(0, 300));
  assert.deepEqual(got.tags, ["c".repeat(19), "eu"]);
  assert.deepEqual(got.players, ["d".repeat(31), "e".repeat(30) + "🚗"]);
});

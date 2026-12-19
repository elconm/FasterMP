// The Atlas backend (lib/mongo.js) against a real 3-node MongoDB replica set and the real driver:
// empty start, eight copies writing at once for ten rounds, a goodbye, icons and the TTL index.
// Not part of `npm test` (it downloads MongoDB). Run it with:
//   npm install --no-save mongodb-memory-server@11 && node scripts/mongo-replset-check.mjs
import { MongoMemoryReplSet } from "mongodb-memory-server";
const L = new URL("../lib/", import.meta.url).href;
const { createMongoBackend } = await import(L + "mongo.js");
const { copyRows, createSyncedStore } = await import(L + "store.js");
const { MongoClient } = await import("mongodb");

const rs = await MongoMemoryReplSet.create({ replSet: { count: 3, storageEngine: "wiredTiger" } });
const uri = rs.getUri();
const ok = (c, m) => { if (!c) { console.log("FAIL:", m); process.exitCode = 1; } else console.log("ok:", m); };
let now = Date.now();
const mk = () => createSyncedStore({
  backend: createMongoBackend({ uri, prefix: "sixm:", copyRows, waitMs: 8000, now: () => now }),
  now: () => now, syncEveryMs: 0, pauseMs: 0, limits: { maxServers: 2000, maxServersPerIp: 2000 },
});
const beat = (st, key) => { const t = Math.floor(now / 1000); return st.put(key, { key, time: t, seen: t, players: [] }, 180, { ownerIp: "192.0.2.1", beatTime: t, nowSec: t }); };

// Empty database: the first sync works and writes nothing it doesn't need.
const first = mk();
ok((await first.all()).length === 0, "startup on empty collections");

// Eight copies, each with its own connection, all syncing at once, 10 rounds.
const copies = Array.from({ length: 8 }, mk);
for (let round = 0; round < 10; round++) {
  now += 1000;
  await Promise.all(copies.map((c, i) => beat(c, `c${i}-r${round}`)));
  await Promise.all(copies.map((c) => c.all()));
}
now += 1000;
for (const c of copies) await c.all();
const client = new MongoClient(uri); await client.connect();
const keys = (await client.db("fastermp").collection("listings").find({}).toArray()).map((d) => d.k);
ok(keys.length === 80 && new Set(keys).size === 80, `concurrent copies lost nothing: ${keys.length} of 80 rows`);
const seen = (await copies[3].all()).length;
ok(seen === 80, `a copy sees all of them: ${seen}`);
const marker = await client.db("fastermp").collection("lists").findOne({ _id: "sixm:synced" });
console.log("marker version", marker.v, "(one per committed write)");

// A goodbye from one copy reaches another.
now += 2000;
const r = await copies[0].remove("c1-r0", { beatTime: Math.floor(now / 1000) });
now += 1000;
ok(r.ok && !(await copies[5].all()).some((s) => s.key === "c1-r0"), "goodbye reached another copy");

// Icons with the real TTL index.
const b = createMongoBackend({ uri, prefix: "sixm:", copyRows, waitMs: 8000 });
await b.setIcon("h", "cG5n", 60);
ok((await b.getIcon("h")) === "cG5n", "icon kept");
const idx = await client.db("fastermp").collection("icons").indexes();
ok(idx.some((i) => i.expireAfterSeconds === 0), "TTL index made");
await client.close();
await rs.stop();
process.exit();

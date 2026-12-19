// The list's copies sharing through MongoDB Atlas: lib/mongo.js with lib/store.js copyRows.

import assert from "node:assert/strict";
import { test } from "node:test";

import { ICON_SWEEP_MS, INDEX_RETRY_MS, createMongoBackend } from "../lib/mongo.js";
import { MONGO_SYNC_EVERY_MS, MONGO_SYNC_PAUSE_MS, copyRows, createSyncedStore } from "../lib/store.js";

// A stand-in for Atlas: the collection and session calls the backend makes. A
// transaction works on its own copy and commits only if no other transaction
// wrote the marker document since it began (what Atlas reports as a write
// conflict, which the backend runs again).
function atlas() {
  const data = { lists: new Map(), listings: new Map(), icons: new Map() };
  const state = { data, down: false, connects: 0, closed: 0, commits: 0, conflicts: 0, before: null,
    indexFails: 0, indexes: 0, slowConnect: 0, starts: 0, commitFails: [] };
  const fail = () => { if (state.down) throw new Error("connection refused"); };
  const clone = (x) => structuredClone(x);
  const markV = () => data.lists.get("sixm:synced")?.v ?? 0;
  const matches = (doc, filter) => Object.entries(filter).every(([key, want]) => {
    if (want && typeof want === "object" && "$in" in want) return want.$in.includes(doc[key]);
    if (want && typeof want === "object" && "$lte" in want) return doc[key] <= want.$lte;
    return doc[key] === want;
  });
  function collection(name) {
    const live = () => data[name];
    const view = (session) => (session?.snap ? session.snap[name] : live());
    const write = (session, op) => {
      fail();
      if (session?.snap) { session.ops.push([name, op]); op(session.snap[name]); } else op(live());
    };
    return {
      async createIndex() {
        fail();
        if (state.indexFails > 0) { state.indexFails--; throw new Error("not allowed"); }
        state.indexes++;
      },
      async findOne({ _id }, { session } = {}) { fail(); return clone(view(session).get(_id) ?? null); },
      find(filter, { session } = {}) {
        return { toArray: async () => { fail(); return [...view(session).values()].filter((d) => matches(d, filter)).map(clone); } };
      },
      async updateOne(filter, update, opts = {}) {
        let matched = 0;
        write(opts.session, (docs) => {
          const doc = docs.get(filter._id);
          if (!doc && !opts.upsert) return;
          const next = doc ? clone(doc) : { _id: filter._id };
          if (update.$set) Object.assign(next, clone(update.$set));
          if (update.$inc) for (const [k, n] of Object.entries(update.$inc)) next[k] = (next[k] ?? 0) + n;
          docs.set(filter._id, next);
          matched = doc ? 1 : 0;
        });
        return { matchedCount: matched };
      },
      async bulkWrite(ops, { session } = {}) {
        write(session, (docs) => {
          for (const op of ops) {
            if (op.replaceOne) docs.set(op.replaceOne.filter._id, { _id: op.replaceOne.filter._id, ...clone(op.replaceOne.replacement) });
            if (op.deleteMany) for (const [k, d] of [...docs]) if (matches(d, op.deleteMany.filter)) docs.delete(k);
          }
        });
      },
      async deleteMany(filter) {
        write(null, (docs) => { for (const [k, d] of [...docs]) if (matches(d, filter)) docs.delete(k); });
      },
    };
  }
  const session = () => ({
    startTransaction() { state.starts++; this.snap = clone(data); this.ops = []; this.base = markV(); this.committed = false; },
    async commitTransaction() {
      fail();
      // Committing again a transaction Atlas already committed answers that it did.
      if (this.committed) return;
      const unknown = () => Object.assign(new Error("reply lost"), { hasErrorLabel: (l) => l === "UnknownTransactionCommitResult" });
      const trouble = state.commitFails.shift();
      if (trouble === "before") throw unknown(); // nothing written; the commit may be retried
      // Another copy committing between this one's reads and its commit.
      if (state.before && this.ops.length) { const f = state.before; state.before = null; await f(); }
      if (this.ops.length && markV() !== this.base) {
        state.conflicts++;
        this.snap = null;
        throw Object.assign(new Error("write conflict"), { hasErrorLabel: (l) => l === "TransientTransactionError" });
      }
      for (const [name, op] of this.ops) op(data[name]);
      if (this.ops.length) state.commits++;
      this.committed = true;
      if (trouble === "after") throw unknown(); // written, but the reply never came
    },
    async abortTransaction() {
      // Atlas refuses to abort a committed transaction.
      if (this.committed) throw new Error("cannot abort after commit");
      this.snap = null;
    },
    async endSession() {},
  });
  state.connect = async () => {
    state.connects++;
    const client = {
      async connect() {
        fail();
        if (state.slowConnect) await new Promise((r) => setTimeout(r, state.slowConnect));
      },
      async close() { state.closed++; },
      db: () => ({ collection }),
      startSession: session,
    };
    return client;
  };
  return state;
}

const at = { ms: 2_000_000 };
const backend = (db) => createMongoBackend({ prefix: "sixm:", copyRows, connect: db.connect, now: () => at.ms, waitMs: 500 });
const make = (db) => createSyncedStore({
  backend: backend(db), now: () => at.ms, syncEveryMs: MONGO_SYNC_EVERY_MS, pauseMs: MONGO_SYNC_PAUSE_MS,
});
const beat = (store, key, ip = "192.0.2.1") => {
  const time = Math.floor(at.ms / 1000);
  return store.put(key, { key, time, seen: time, players: [] }, 180, { ownerIp: ip, beatTime: time, nowSec: time });
};
const names = async (store) => (await store.all()).map((s) => s.key).sort();
const shared = (db) => [...db.data.listings.values()].map((d) => d.k).sort();

test("two copies agree within seconds through Atlas", async () => {
  const db = atlas();
  const one = make(db);
  const two = make(db);
  await beat(one, "a");
  await one.all();
  assert.deepEqual(await names(two), ["a"]);
  at.ms += 1_000;
  await beat(two, "b");
  at.ms += MONGO_SYNC_EVERY_MS + 1;
  await two.all();
  assert.deepEqual(await names(one), ["a", "b"]);
  assert.deepEqual(shared(db), ["a", "b"]);
  assert.equal(db.connects, 2, "one connection per copy, kept");
});

test("a goodbye reaches the other copy and isn't brought back", async () => {
  const db = atlas();
  const one = make(db);
  const two = make(db);
  await beat(one, "a");
  await one.all();
  assert.deepEqual(await names(two), ["a"]);
  at.ms += 2_000;
  assert.equal((await one.remove("a", { beatTime: Math.floor(at.ms / 1000) })).ok, true);
  at.ms += MONGO_SYNC_EVERY_MS + 1;
  assert.deepEqual(await names(two), []);
  assert.equal(JSON.parse(db.data.listings.get("sixm:synced:a").raw).gone, true);
});

test("a copy that wrote meanwhile isn't overwritten: the loser reads again", async () => {
  const db = atlas();
  const one = make(db);
  const two = make(db);
  await beat(one, "a");
  await one.all();
  await two.all();
  at.ms += 1_000;
  await beat(two, "b");
  await beat(one, "c");
  // While two copies its row, one's copy lands first.
  db.before = async () => {
    at.ms += MONGO_SYNC_EVERY_MS + 1;
    await one.all();
  };
  at.ms += MONGO_SYNC_EVERY_MS + 1;
  await two.all();
  assert.equal(db.conflicts, 1, "two's first try lost to one's commit");
  assert.deepEqual(shared(db), ["a", "b", "c"]);
  assert.deepEqual(await names(two), ["a", "b", "c"]);
});

test("a commit whose reply is lost is committed again, never run as a new transaction", async () => {
  for (const trouble of ["after", "before", "before"]) {
    const db = atlas();
    const store = make(db);
    await store.all();
    const started = db.starts;
    db.commitFails = trouble === "after" ? ["after"] : ["before", "before"];
    at.ms += MONGO_SYNC_EVERY_MS + 1;
    await beat(store, "a");
    await store.all();
    assert.equal(db.starts - started, 1, `${trouble}: one transaction, its commit retried`);
    assert.equal(db.commits, 1, `${trouble}: written once`);
    assert.deepEqual(shared(db), ["a"]);
    assert.equal(db.data.lists.get("sixm:synced").v, 1, `${trouble}: the marker moved once`);
  }
});

test("Atlas down: the list goes on from memory and catches up a minute later", async (t) => {
  t.mock.method(console, "error", () => {});
  const db = atlas();
  db.down = true;
  const store = make(db);
  assert.equal((await beat(store, "a")).ok, true);
  assert.deepEqual(await names(store), ["a"]);
  db.down = false;
  at.ms += MONGO_SYNC_PAUSE_MS + 1;
  await beat(store, "a");
  await names(store);
  assert.deepEqual(shared(db), ["a"]);
});

test("the shared caps hold across copies", async () => {
  const db = atlas();
  const limits = { maxServers: 2, maxServersPerIp: 1 };
  const mk = () => createSyncedStore({ backend: backend(db), now: () => at.ms, limits, syncEveryMs: MONGO_SYNC_EVERY_MS });
  const one = mk();
  const two = mk();
  await beat(one, "a", "192.0.2.1");
  await one.all();
  await beat(two, "b", "192.0.2.1"); // same owner as a: one per address
  await beat(two, "c", "192.0.2.2");
  at.ms += MONGO_SYNC_EVERY_MS + 1;
  await two.all();
  assert.deepEqual(shared(db), ["a", "c"]);
});

test("icons are kept for their time and then not given", async () => {
  const db = atlas();
  const b = backend(db);
  await b.setIcon("h1", "cG5n", 60);
  assert.equal(await b.getIcon("h1"), "cG5n");
  assert.equal(await b.getIcon("nope"), null);
  at.ms += 61_000;
  assert.equal(await b.getIcon("h1"), null, "expired, even before Atlas deletes it");
});

test("a broken listing document is skipped, not a crash", async () => {
  const db = atlas();
  for (const [id, doc] of [["sixm:synced:a", { set: "sixm:synced", k: "a", raw: 5 }],
    ["sixm:synced:b", { set: "sixm:synced", k: "b", raw: "not json" }], ["sixm:synced:x", { set: "sixm:synced" }]]) {
    db.data.listings.set(id, { _id: id, ...doc });
  }
  const store = make(db);
  await beat(store, "c");
  assert.deepEqual(await names(store), ["c"]);
  assert.deepEqual(shared(db), ["c"], "and cleaned up");
  assert.equal(db.data.lists.get("sixm:synced").v, 1);
});

test("one document per listing: a list far past 16 MB still syncs", async () => {
  const db = atlas();
  const store = createSyncedStore({ backend: backend(db), now: () => at.ms, limits: { maxServers: 2000, maxServersPerIp: 2000 } });
  const big = "x".repeat(64 * 1024);
  for (let i = 0; i < 300; i++) {
    const time = Math.floor(at.ms / 1000);
    await store.put(`s${i}`, { key: `s${i}`, time, seen: time, players: [], description: big }, 180, { ownerIp: "192.0.2.1", beatTime: time, nowSec: time });
  }
  await store.all();
  assert.equal(db.data.listings.size, 300);
  const total = [...db.data.listings.values()].reduce((n, d) => n + d.raw.length, 0);
  const most = Math.max(...[...db.data.listings.values()].map((d) => d.raw.length));
  assert.ok(total > 16 * 1024 * 1024 && most < 100 * 1024, `${total} bytes in all, ${most} in the largest`);
});

test("a connection that comes up after the wait is closed, and the next sync connects anew", async (t) => {
  t.mock.method(console, "error", () => {});
  const db = atlas();
  db.slowConnect = 800; // past the 500 ms wait
  const store = make(db);
  await beat(store, "a");
  await names(store);
  await new Promise((r) => setTimeout(r, 900));
  assert.equal(db.closed, 1, "the late client was closed");
  db.slowConnect = 0;
  at.ms += MONGO_SYNC_PAUSE_MS + 1;
  await beat(store, "a");
  await names(store);
  assert.deepEqual(shared(db), ["a"]);
  assert.equal(db.connects, 2);
});

test("no expiry index: it is tried again later, and run-out icons are deleted hourly", async (t) => {
  const said = t.mock.method(console, "error", () => {});
  const db = atlas();
  db.indexFails = 1;
  const b = backend(db);
  await b.setIcon("old", "cG5n", 60);
  assert.equal(db.indexes, 0);
  assert.equal(said.mock.callCount(), 1);
  at.ms += 61_000;
  await b.setIcon("new", "cG5n", 60);
  assert.equal(db.indexes, 0, "not before INDEX_RETRY_MS");
  at.ms += INDEX_RETRY_MS;
  await b.setIcon("newer", "cG5n", 60);
  assert.equal(db.indexes, 1, "made on the next try");
  at.ms += ICON_SWEEP_MS;
  await b.setIcon("last", "cG5n", 60);
  assert.deepEqual([...db.data.icons.keys()].sort(), ["sixm:last"], "run-out icons deleted");
});

test("copyRows keeps a newer version, refuses an expired one and reports changes", () => {
  const row = (k, time, until, extra = {}) => [k, JSON.stringify({ value: { key: k, time }, until, owner: "o", ...extra })];
  const old = [row("a", 1, 9_999)];
  assert.equal(copyRows(old, [], 100, 10, 10, 20).changed, false);
  const newer = copyRows(old, [row("a", 2, 9_999)], 100, 10, 10, 20);
  assert.equal(newer.changed, true);
  assert.equal(JSON.parse(newer.rows.get("a")).value.time, 2);
  assert.equal(copyRows(old, [row("a", 0, 9_999)], 100, 10, 10, 20).changed, false, "older loses");
  assert.equal(copyRows(old, [], 10_000, 10, 10, 20).rows.size, 0, "expired");
  assert.equal(copyRows([row("a", 1, 9_999, { owner: 5 })], [], 100, 10, 10, 20).rows.size, 0, "foreign");
});

// The port against the real Lua: the same random rows through COPY on Redis and through copyRows.
const REDIS_URL = (process.env.UPSTASH_REDIS_REST_URL || "").trim().replace(/\/+$/, "");
const REDIS_TOKEN = (process.env.UPSTASH_REDIS_REST_TOKEN || "").trim();

test("copyRows agrees with the COPY script on real Redis", {
  skip: REDIS_URL && REDIS_TOKEN ? false : "set UPSTASH_REDIS_REST_URL and UPSTASH_REDIS_REST_TOKEN to run",
}, async () => {
  const { COPY } = await import("../lib/store.js");
  const redis = async (cmd) => {
    const r = await fetch(REDIS_URL, { method: "POST", headers: { Authorization: `Bearer ${REDIS_TOKEN}`, "Content-Type": "application/json" }, body: JSON.stringify(cmd) });
    const { result, error } = await r.json();
    if (error) throw new Error(error);
    return result;
  };
  let seed = 7;
  const rand = (n) => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed % n; };
  const now = 1_000;
  for (let round = 0; round < 200; round++) {
    const cap = 1 + rand(5), per = 1 + rand(3), limit = cap + 1 + rand(4);
    const row = () => {
      const k = `k${rand(8)}`;
      const m = { value: { key: rand(10) ? k : "other", time: rand(6) }, until: now - 5 + rand(20), owner: `o${rand(3)}` };
      if (rand(3) === 0) { m.gone = true; m.owner = ""; }
      return [k, rand(25) ? JSON.stringify(m) : "{not json"];
    };
    const old = new Map();
    for (let i = rand(8); i > 0; i--) { const [k, raw] = row(); old.set(k, raw); }
    const incoming = Array.from({ length: rand(8) }, row);
    const key = `sixm-test:copy:${round}`;
    await redis(["DEL", key]);
    if (old.size) await redis(["HSET", key, ...[...old].flat()]);
    const flat = await redis(["EVAL", COPY, "1", key, ...[now, cap, per, limit].map(String), ...incoming.flat()]);
    const lua = new Map();
    for (let i = 0; i < flat.length; i += 2) lua.set(flat[i], flat[i + 1]);
    const js = copyRows([...old], incoming, now, cap, per, limit).rows;
    assert.deepEqual([...js].sort(), [...lua].sort(), `round ${round}: cap ${cap} per ${per} limit ${limit}`);
    await redis(["DEL", key]);
  }
});

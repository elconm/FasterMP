"use client";

import { occupancy } from "./occupancy";
import { useEffect, useRef, useState } from "react";
import {
  ArrowUpRight,
  Check,
  ChevronDown,
  Copy,
  Globe2,
  Radio,
  RefreshCw,
  Search,
  Server,
  SlidersHorizontal,
  Star,
  Users,
} from "lucide-react";

const protocol = 11;
const savedKey = "fastermp.favourites";
const toggle = (items, item) =>
  items.includes(item) ? items.filter((x) => x !== item) : [...items, item];

function uptime(since, now) {
  const minutes = Math.max(0, Math.floor((now / 1000 - since) / 60));
  return minutes < 60
    ? minutes + "m"
    : minutes < 1440
      ? Math.floor(minutes / 60) + "h"
      : Math.floor(minutes / 1440) + "d";
}

function Listing({ s, saved, onSave, now }) {
  const [expanded, expand] = useState(false);
  const [copy, setCopy] = useState("");
  useEffect(() => {
    if (!copy) return;
    const timer = setTimeout(() => setCopy(""), 2200);
    return () => clearTimeout(timer);
  }, [copy]);
  async function copyJoin() {
    try {
      await navigator.clipboard.writeText(
        `mod sixm join ${s.join} ${s.fingerprint}`,
      );
      setCopy("Copied");
    } catch {
      setCopy("Clipboard unavailable");
    }
  }
  return (
    <article>
      <div className="row">
        <button
          aria-label={`Favourite ${s.name}`}
          aria-pressed={saved}
          onClick={onSave}
        >
          <Star fill={saved ? "currentColor" : "none"} />
        </button>
        <button
          className="title"
          aria-expanded={expanded}
          onClick={() => expand(!expanded)}
        >
          <strong>
            {s.name}
            <ChevronDown size={15} />
          </strong>
          {s.description && <span>{s.description}</span>}
          {s.version !== protocol && (
            <em>
              Requires protocol {s.version} · Current version is {protocol}
            </em>
          )}
        </button>
        <span className="capacity">
          <Users size={16} />
          {occupancy(s)} / {s.max_players}
        </span>
        <span className="age">{uptime(s.since, now)}</span>
        <button
          title="Copy join command"
          aria-label="Copy join command"
          onClick={copyJoin}
        >
          {copy === "Copied" ? <Check /> : <Copy />}
        </button>
        <a
          className="primary"
          href={`sixm://join/${encodeURIComponent(s.join)}?fp=${s.fingerprint}`}
        >
          Join <ArrowUpRight size={17} />
        </a>
      </div>
      {copy && (
        <div role="status" className="feedback">
          {copy}
        </div>
      )}
      {expanded && (
        <dl>
          <dt>Players</dt>
          <dd>{s.players.join(", ") || (occupancy(s) ? "Names hidden" : "Nobody yet")}</dd>
          <dt>Tags</dt>
          <dd>{s.tags.join(", ") || "None"}</dd>
          <dt>Address</dt>
          <dd>{s.join}</dd>
          <dt>Certificate</dt>
          <dd>{s.fingerprint}</dd>
        </dl>
      )}
    </article>
  );
}

export default function Directory() {
  const [servers, setServers] = useState([]);
  const [now, setNow] = useState(0);
  const [failed, fail] = useState(false);
  const [busy, setBusy] = useState(true);
  const [query, search] = useState("");
  const [saved, save] = useState([]);
  const [favourites, tab] = useState(false);
  const [filters, showFilters] = useState(false);
  const [hideFull, full] = useState(false);
  const [hideEmpty, empty] = useState(false);
  const [tags, choose] = useState([]);
  const [sort, order] = useState("players-");

  const input = useRef(null);
  const request = useRef(null);

  async function refresh() {
    if (request.current) return;
    const controller = new AbortController();
    request.current = controller;
    setBusy(true);
    try {
      const response = await fetch("/api/servers", {
        cache: "no-store",
        signal: AbortSignal.any([
          controller.signal,
          AbortSignal.timeout(10000),
        ]),
      });
      if (!response.ok) throw Error();
      const data = await response.json();
      if (!Array.isArray(data.servers)) throw Error();
      setServers(data.servers);
      setNow(Date.now());
      fail(false);
    } catch {
      if (!controller.signal.aborted) fail(true);
    } finally {
      if (request.current === controller) {
        request.current = null;
        setBusy(false);
      }
    }
  }
  useEffect(() => {
    try {
      const values = JSON.parse(localStorage.getItem(savedKey));
      if (Array.isArray(values)) save(values);
    } catch {}
    refresh();
    // Once a minute, and not while the tab is hidden.
    const timer = setInterval(() => { if (!document.hidden) refresh(); }, 60000);
    function shortcut(e) {
      if (e.key === "/" && document.activeElement !== input.current) {
        e.preventDefault();
        input.current.focus();
      }
    }
    window.addEventListener("keydown", shortcut);
    return () => {
      clearInterval(timer);
      request.current?.abort();
      request.current = null;
      window.removeEventListener("keydown", shortcut);
    };
  }, []);
  function favourite(key) {
    const next = toggle(saved, key);
    save(next);
    try {
      localStorage.setItem(savedKey, JSON.stringify(next));
    } catch {}
  }
  const q = query.trim().toLowerCase();
  const count = tags.length + Number(hideEmpty) + Number(hideFull);
  const clear = () => {
    search("");
    choose([]);
    full(false);
    empty(false);
  };
  const choices = [
    ...new Set([...tags, ...servers.flatMap((s) => s.tags)]),
  ].sort();
  const rows = servers
    .filter(
      (s) =>
        (!favourites || saved.includes(s.key)) &&
        (!hideFull || occupancy(s) < s.max_players) &&
        (!hideEmpty || occupancy(s)) &&
        tags.every((t) => s.tags.includes(t)) &&
        (!q ||
          [s.name, s.description, s.join, ...s.tags, ...s.players].some((v) =>
            v.toLowerCase().includes(q),
          )),
    )
    .sort((a, b) => {
      const diff = sort.startsWith("name")
        ? a.name.localeCompare(b.name)
        : sort.startsWith("since")
          ? a.since - b.since
          : occupancy(a) - occupancy(b);
      return sort.endsWith("-") ? -diff : diff;
    });
  const filtering = Boolean(q || count);
  return (
    <>
      <main>
        <section className="hero">
          <div className="cityBand" aria-hidden="true" />
          <div className="intro">
            <div className="kicker">
              <i /> Multiplayer network
            </div>
            <h1>Server browser</h1>
            <div className="stats">
              <Server />
              {now ? servers.length : "–"} servers <b />
              <Users />
              {now
                ? servers.reduce((n, s) => n + occupancy(s), 0)
                : "–"}{" "}
              players online
            </div>
          </div>
        </section>
        <div className="bar">
          <button aria-pressed={!favourites} onClick={() => tab(false)}>
            <Globe2 />
            All servers
          </button>
          <button aria-pressed={favourites} onClick={() => tab(true)}>
            <Star />
            Favourites
          </button>
          <button
            className="reload"
            onClick={refresh}
            disabled={busy}
            aria-label="Refresh list"
          >
            <RefreshCw className={busy ? "spin" : ""} />
            <span>Refresh</span>
          </button>
        </div>
        <div className="tools">
          <label className="search">
            <Search />
            <input
              ref={input}
              type="search"
              aria-label="Search servers"
              placeholder="Search servers, tags or players"
              value={query}
              onChange={(e) => search(e.target.value)}
            />
            <kbd>/</kbd>
          </label>
          <button aria-expanded={filters} onClick={() => showFilters(!filters)}>
            <SlidersHorizontal />
            Filters {count || ""}
          </button>
          <label className="sort">
            <select
              aria-label="Sort servers"
              value={sort}
              onChange={(e) => order(e.target.value)}
            >
              <option value="players-">Most players</option>
              <option value="players+">Fewest players</option>
              <option value="name+">Name A–Z</option>
              <option value="name-">Name Z–A</option>
              <option value="since-">Newest first</option>
              <option value="since+">Longest online</option>
            </select>
            <ChevronDown />
          </label>
        </div>
        {filters && (
          <div className="filters">
            <label>
              <input
                type="checkbox"
                checked={hideFull}
                onChange={() => full(!hideFull)}
              />{" "}
              Hide full
            </label>
            <label>
              <input
                type="checkbox"
                checked={hideEmpty}
                onChange={() => empty(!hideEmpty)}
              />{" "}
              Hide empty
            </label>
            <button onClick={clear}>Clear all</button>
            {choices.length > 0 && (
              <div>
                {choices.map((t) => (
                  <button
                    key={t}
                    aria-pressed={tags.includes(t)}
                    onClick={() => choose(toggle(tags, t))}
                  >
                    {t}
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
        {failed && now > 0 && (
          <p role="alert">Refresh failed. Showing the last available list.</p>
        )}
        <section className="list" aria-label="Servers">
          <div className="row labels">
            <span>Server</span>
            <span>Players</span>
            <span>Uptime</span>
          </div>
          {rows.map((s) => (
            <Listing
              key={s.key}
              s={s}
              now={now}
              saved={saved.includes(s.key)}
              onSave={() => favourite(s.key)}
            />
          ))}
          {!rows.length && (
            <div className="empty" role="status">
              <div className="signal">
                {filtering ? <Search /> : favourites ? <Star /> : <Radio />}
              </div>
              <h2>
                {!now
                  ? failed
                    ? "Couldn’t reach the directory"
                    : "Finding servers…"
                  : filtering
                    ? "No matching servers"
                    : favourites
                      ? "No favourites online"
                      : "No servers online"}
              </h2>
              {!now ? (
                failed && <button onClick={refresh}>Try again</button>
              ) : filtering ? (
                <button onClick={clear}>Clear search and filters</button>
              ) : (
                <span>
                  {favourites
                    ? "Star a server to see it here when it’s online."
                    : "Start a server and invite your friends to join."}
                </span>
              )}
            </div>
          )}
        </section>
        <footer>
          <span>
            <i className={failed ? "offline" : ""} />
            {failed ? "Disconnected" : now ? "Live updates" : "Connecting"}
          </span>
          Refreshes every 15 seconds
        </footer>
        <div className="assist">
          <a href="/docs">How to join &rarr;</a>
          <a href="/docs/hosting">List your server &rarr;</a>
        </div>
      </main>
    </>
  );
}

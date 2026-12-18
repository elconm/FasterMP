"use client";
import { occupancy } from "./occupancy";
import { createContext, useContext, useEffect, useState } from "react";
import Link from "next/link";
import { ArrowRight, Users } from "lucide-react";

const Ctx = createContext(null);

// One poll of the directory, shared by the stats strip and the server preview.
export function LiveProvider({ children }) {
  const [state, set] = useState({ servers: null, failed: false });
  useEffect(() => {
    let alive = true;
    async function load() {
      try {
        const r = await fetch("/api/servers", {
          cache: "no-store",
          signal: AbortSignal.timeout(10000),
        });
        if (!r.ok) throw Error();
        const data = await r.json();
        if (!Array.isArray(data.servers)) throw Error();
        if (alive) set({ servers: data.servers, failed: false });
      } catch {
        if (alive) set((s) => ({ ...s, failed: true }));
      }
    }
    load();
    const timer = setInterval(() => { if (!document.hidden) load(); }, 60000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, []);
  return <Ctx.Provider value={state}>{children}</Ctx.Provider>;
}

export function LiveStats() {
  const { servers, failed } = useContext(Ctx);
  const known = servers && !failed;
  const players = known
    ? servers.reduce((n, s) => n + occupancy(s), 0)
    : null;
  return (
    <div className="hStats" aria-live="polite">
      <div>
        <b>{known ? servers.length : "–"}</b>
        <span>servers online</span>
      </div>
      <div>
        <b>{known ? players : "–"}</b>
        <span>players right now</span>
      </div>
      <div>
        <b>Free</b>
        <span>and open source</span>
      </div>
      <div>
        <b>Auto</b>
        <span>updates after install</span>
      </div>
    </div>
  );
}

export function LiveServers() {
  const { servers, failed } = useContext(Ctx);
  if (!servers && !failed)
    return (
      <div className="hServers" aria-busy="true">
        {[0, 1, 2].map((i) => (
          <div className="hServer ghost" key={i} />
        ))}
      </div>
    );
  const top = (servers || [])
    .slice()
    .sort((a, b) => occupancy(b) - occupancy(a))
    .slice(0, 3);
  if (!top.length)
    return (
      <div className="hEmpty">
        <p>
          {failed
            ? "The directory couldn’t be reached just now."
            : "No public servers are online right now."}{" "}
          Host one and it appears here within a minute.
        </p>
        <Link href="/docs/hosting">
          Host a server <ArrowRight />
        </Link>
      </div>
    );
  return (
    <div className="hServers">
      {top.map((s) => {
        const full = Math.min(1, occupancy(s) / Math.max(1, s.max_players));
        return (
          <Link className="hServer" href="/servers" key={s.key}>
            <div className="hServerTop">
              <b>{s.name}</b>
              <span>
                <Users /> {occupancy(s)}/{s.max_players}
              </span>
            </div>
            <p>
              {s.description ||
                (s.tags.length ? s.tags.join(" · ") : "Community server")}
            </p>
            <div className="hBar" aria-hidden="true">
              <i style={{ width: `${full * 100}%` }} />
            </div>
          </Link>
        );
      })}
    </div>
  );
}

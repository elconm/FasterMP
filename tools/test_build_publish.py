#!/usr/bin/env python3
"""Publishes a pull request's test build (.github/workflows/test-build.yml).

The `test` workflow builds every pull request and keeps a zip of it as the artifact
`test-build`. Nothing is handed to testers until a maintainer puts the `test-build`
label on the pull request. Then this keeps one pre-release, `test-pr-<N>`, in step with
the pull request:

- published: the zip as `FasterMP-test-pr<N>.zip`, a link that needs no GitHub sign-in and
  stays the same for the pull request's life; never "latest", so no updater, launcher or
  website takes it. One comment on the pull request, edited in place, and one post in
  Fluxer's test-builds channel (`FLUXER_WEBHOOK`, optional), edited for newer commits;
  both only once the download is up and checked.
- removed: with the label off or the pull request closed, the pre-release and its tag go.

It runs after a pull request's `test` run, or after `test-build-event.yml` noted a label put on
or taken off or the pull request closed (GitHub doesn't run `pull_request_target` here). Such a
run only says which pull request to look at (`resolve`): nothing it says is trusted. What
happens is decided from the pull request as it is now (`reconcile`), one run at a time per pull
request (the workflow's lock), and checked again right before each change: a late or stale
event can't publish a build whose label came off, nor remove one that should stay.

New commits of a branch in this repository are published while the label stays on. From a
fork, only a head commit that was there before the label went on: the pull request's timeline
must show the label put on by someone who can write here after every `test` run of that commit
began. A newer commit needs the label put on again.

It runs from the default branch and never runs code from the pull request. It takes the
three programs from the `test` run of that exact commit and repository, checks the zip
(exact, unique, bounded entries; `build.txt` naming this pull request, commit and base),
and builds the zip testers get itself, with the installer and README from the default
branch. The title and description are only ever text.

  python3 tools/test_build_publish.py resolve     # which pull request (GITHUB_OUTPUT pr=)
  python3 tools/test_build_publish.py reconcile   # bring it in step (PR=<number>)
  python3 tools/test_test_build_publish.py        # tests
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

LABEL = "test-build"
WORKFLOW_PATH = ".github/workflows/test.yml"
EVENT_PATH = ".github/workflows/test-build-event.yml"
# Who may approve a fork's commit by putting the label on.
WRITERS = {"admin", "maintain", "write"}
ARTIFACT = "test-build"
MARK = "<!-- fastermp-test-build"
# The artifact's zip: exactly these, at its top, each at most so many bytes unpacked.
FILES = {
    "sixm.dll": 128 << 20,
    "sixm_host.dll": 32 << 20,
    "sixm-server.exe": 128 << 20,
    "README.txt": 64 << 10,
    "test-install.bat": 64 << 10,
    "build.txt": 4 << 10,
}
# What testers get from the artifact; the rest comes from the default branch.
PROGRAMS = ("sixm.dll", "sixm_host.dll", "sixm-server.exe")
TRUSTED = Path(__file__).resolve().parent / "test-build"
MOST_ZIP = 256 << 20
PURPLE = 9133302
# Whose comment holds the approval. The pull request's author can't edit it. Another login only
# to try this script by hand.
BOT = os.environ.get("TEST_BUILD_BOT") or "github-actions[bot]"
NO_MENTION = "@" + chr(0x200B)


def tag(pr: int) -> str:
    return f"test-pr-{pr}"


def asset(pr: int) -> str:
    return f"FasterMP-test-pr{pr}.zip"


def download_url(repo: str, pr: int) -> str:
    return f"https://github.com/{repo}/releases/download/{tag(pr)}/{asset(pr)}"


def is_fork(pr: dict, repo: str) -> bool:
    return (pr["head"].get("repo") or {}).get("full_name") != repo


# ---- deciding ---------------------------------------------------------------


def resolve(event: str, payload: dict) -> dict:
    """Which pull request a finished run is about: `pr` (a number), `sha` and `head_repo` (to look
    it up by its head), or `skip`. Nothing else in the run is believed."""
    if event != "workflow_run":
        return {"skip": f"event {event}"}
    run = payload.get("workflow_run") or {}
    if run.get("event") != "pull_request" or run.get("path") not in (WORKFLOW_PATH, EVENT_PATH):
        return {"skip": "not a pull request's test or test build event run"}
    if run.get("path") == WORKFLOW_PATH and run.get("conclusion") != "success":
        return {"skip": f"build {run.get('conclusion')}"}
    if run.get("conclusion") == "skipped":
        return {"skip": "another label"}
    prs = [p["number"] for p in run.get("pull_requests") or []]
    if prs:
        return {"pr": prs[0]}
    return {"sha": run["head_sha"], "head_repo": (run.get("head_repository") or {}).get("full_name")}


def label_put_on(timeline: list, can_write) -> str | None:
    """When the `test-build` label was last put on by someone who can write here, or None."""
    times = [e["created_at"] for e in timeline
             if e.get("event") == "labeled" and (e.get("label") or {}).get("name") == LABEL
             and can_write((e.get("actor") or {}).get("login"))]
    return max(times) if times else None


def fork_approved(labelled: str | None, runs: list, pr: dict) -> bool:
    """A fork's head is approved when the label went on after every `test` run of that commit
    began: it was the head a maintainer saw. Times are GitHub's own."""
    mine = [r["created_at"] for r in runs if r.get("path") == WORKFLOW_PATH and r.get("event") == "pull_request"
            and r.get("head_sha") == pr["head"]["sha"]]
    return bool(labelled and mine and max(mine) < labelled)


def desired(pr: dict, approved: bool, repo: str, run: int | None) -> tuple[str, str]:
    """What the pull request's test build should be now: `publish`, `remove` or `keep` (leave
    what is there), and why. `approved`: a fork's head was labelled (see [`fork_approved`])."""
    if pr.get("state") != "open":
        return "remove", "the pull request is closed"
    if LABEL not in {label["name"] for label in pr.get("labels", [])}:
        return "remove", f"the `{LABEL}` label is off"
    if is_fork(pr, repo) and not approved:
        return "keep", "a fork's commit newer than the label: take the label off and put it on again to publish it"
    if run is None:
        return "keep", "its build isn't finished or didn't pass yet"
    return "publish", f"commit {pr['head']['sha'][:7]}"


def still(pr: dict, sha: str, approved: bool, repo: str) -> str | None:
    """Why `sha` must not be (or stay) published, from the pull request as it is now; None: fine."""
    what, why = desired(pr, approved, repo, 0)
    if what != "publish":
        return why
    if pr["head"]["sha"] != sha:
        return "the pull request has moved on"
    return None


def pick_run(runs: list, pr: dict, repo: str) -> int | None:
    """The newest passed `test` run of the pull request's exact head, from its own repository."""
    head_repo = (pr["head"].get("repo") or {}).get("full_name")
    for r in sorted(runs, key=lambda r: r.get("run_number", 0), reverse=True):
        if (r.get("path") == WORKFLOW_PATH and r.get("event") == "pull_request"
                and r.get("conclusion") == "success" and r.get("head_sha") == pr["head"]["sha"]
                and (r.get("head_repository") or {}).get("full_name") == head_repo
                and (r.get("repository") or {}).get("full_name") == repo):
            return r["id"]
    return None


def build_fields(text: str) -> dict:
    """`build.txt`'s `key=value` lines."""
    out = {}
    for line in text.splitlines():
        key, eq, value = line.partition("=")
        if eq and re.fullmatch(r"[a-z]+", key):
            if key in out:
                raise ValueError(f"build.txt names {key} twice")
            out[key] = value.strip()
    return out


def check_zip(path: Path, pr: dict) -> dict[str, bytes]:
    """The artifact's programs, once `path` is a test build's zip of exactly `pr`'s head on its
    base: the expected entries once each, plain files, within their sizes. Raises otherwise."""
    if path.stat().st_size > MOST_ZIP:
        raise ValueError("the zip is too large")
    with zipfile.ZipFile(path) as z:
        infos = z.infolist()
        names = [i.filename for i in infos]
        if len(names) != len(set(names)) or set(names) != set(FILES):
            raise ValueError(f"the zip holds {sorted(names)}, not {sorted(FILES)}")
        for i in infos:
            if i.is_dir() or (i.external_attr >> 16) & 0o170000 not in (0, 0o100000):
                raise ValueError(f"{i.filename} isn't a plain file")
            if i.file_size > FILES[i.filename]:
                raise ValueError(f"{i.filename} is too large")
        got = {}
        for name in ["build.txt", *PROGRAMS]:
            with z.open(name) as f:
                data = f.read(FILES[name] + 1)
            if len(data) > FILES[name]:
                raise ValueError(f"{name} is too large")
            got[name] = data
    fields = build_fields(got.pop("build.txt").decode("utf-8-sig", "replace"))
    want = {"pr": str(pr["number"]), "head": pr["head"]["sha"], "base": pr["base"]["ref"]}
    for key, value in want.items():
        if fields.get(key) != value:
            raise ValueError(f"build.txt says {key}={fields.get(key)!r}, not {value!r}")
    return got


def build_txt(repo: str, pr: dict, run: int) -> str:
    n, sha = pr["number"], pr["head"]["sha"]
    return "\r\n".join([
        f"FasterMP test build of pull request #{n}",
        f"https://github.com/{repo}/pull/{n}",
        f"Commit {sha}, merged onto {pr['base']['ref']} for this build",
        f"Tag in the game: TEST BUILD PR #{n} · {sha[:7]}",
        f"Built by https://github.com/{repo}/actions/runs/{run}",
        "",
        f"pr={n}",
        f"head={sha}",
        f"base={pr['base']['ref']}",
        f"run={run}",
    ]) + "\r\n"


def tester_zip(path: Path, programs: dict[str, bytes], build: str, trusted: Path = TRUSTED) -> None:
    """The zip testers get: the programs, this `build.txt`, and the default branch's installer
    and README (never the pull request's)."""
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in programs.items():
            z.writestr(name, data)
        z.writestr("build.txt", build)
        for name in ("README.txt", "test-install.bat"):
            z.writestr(name, (trusted / name).read_bytes())


def what_to_test(body: str | None) -> str:
    """The pull request's "What to test" section, as written (no heading), or ""."""
    lines = (body or "").replace("\r\n", "\n").split("\n")
    out, inside = [], False
    for line in lines:
        heading = re.match(r"^\s{0,3}#{1,6}\s+(.*?)\s*#*\s*$", line)
        if heading:
            if inside:
                break
            inside = re.fullmatch(r"what to test\??:?", heading.group(1).strip(), re.I) is not None
            continue
        if inside:
            out.append(line)
    return re.sub(r"<!--.*?-->", "", "\n".join(out), flags=re.S).strip()


def quiet(text: str, most: int) -> str:
    """`text` for a public channel: no mentions of anyone, at most `most` characters."""
    text = re.sub(r"<(@[!&]?|#)\d+>", "", text)
    text = text.replace("@", NO_MENTION)
    return text if len(text) <= most else text[: most - 1].rstrip() + "…"


def fluxer_in(notes: str | None) -> str | None:
    m = re.search(r"<!-- fluxer=(\d{1,25}) -->", notes or "")
    return m.group(1) if m else None


def published_in(notes: str | None) -> str | None:
    m = re.search(r"<!-- published=([0-9a-f]{40}) -->", notes or "")
    return m.group(1) if m else None


def notes(repo: str, pr: dict, fluxer: str | None) -> str:
    n, sha = pr["number"], pr["head"]["sha"]
    test = what_to_test(pr.get("body"))
    return "\n".join([
        f"**Test build of [#{n}](https://github.com/{repo}/pull/{n}): {quiet(pr['title'], 200)}**",
        "",
        f"Commit `{sha[:7]}`, merged onto `{pr['base']['ref']}` for this build. Not a release: "
        "it never updates itself, and nothing takes it as one.",
        "",
        f"**Download:** [{asset(n)}]({download_url(repo, n)}): extract it, close the game, run "
        "`test-install.bat`. `test-install.bat undo` puts the release back. "
        f"[Tester guide](https://github.com/{repo}/blob/main/docs/players/test-builds.md)",
        "",
        "**What to test**",
        "",
        quiet(test, 3000) if test else "_The pull request doesn't say: see its description._",
        "",
        ("New commits on this fork's pull request are published only when the label is put on again."
         if is_fork(pr, repo) else "Updated by itself with each new commit while the `test-build` label is on."),
        "",
        f"<!-- published={sha} -->",
        f"<!-- fluxer={fluxer} -->" if fluxer else "",
    ]).rstrip() + "\n"


def comment(repo: str, n: int, sha: str | None, said: str) -> str:
    lines = [f"{MARK} -->", "### 🧪 Test build", "", said]
    if sha:
        lines += ["", f"**[{asset(n)}]({download_url(repo, n)})** (commit `{sha[:7]}`): extract it, "
                  "close the game, run `test-install.bat`; `test-install.bat undo` goes back to the release. "
                  f"[Tester guide](https://github.com/{repo}/blob/main/docs/players/test-builds.md)"]
    return "\n".join(lines) + "\n"


def fluxer_post(repo: str, pr: dict) -> dict:
    n, sha = pr["number"], pr["head"]["sha"]
    test = what_to_test(pr.get("body"))
    return {
        "content": f"🧪 New test build: pull request #{n}. Download: <{download_url(repo, n)}>",
        "embeds": [{
            "title": quiet(f"🧪 #{n}: {pr['title']}", 240),
            "url": f"https://github.com/{repo}/pull/{n}",
            "color": PURPLE,
            "description": quiet(test, 3500) if test else "The pull request doesn't say what to test: see its description.",
            "fields": [
                {"name": "⬇️ Download", "value": f"[{asset(n)}]({download_url(repo, n)})", "inline": False},
                {"name": "Commit", "value": f"`{sha[:7]}`", "inline": True},
                {"name": "Install", "value": "Close the game, run `test-install.bat`. Undo: `test-install.bat undo`", "inline": True},
            ],
        }],
        "allowed_mentions": {"parse": []},
    }


# ---- doing ------------------------------------------------------------------


def gh(*args: str, check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(["gh", *args], text=True, capture_output=True, check=check)


def api(path: str, *args: str) -> object:
    return json.loads(gh("api", path, *args).stdout or "null")


def live(repo: str, n: int) -> dict:
    return api(f"repos/{repo}/pulls/{n}")


def bot_comment(repo: str, n: int) -> dict | None:
    for page in json.loads(gh("api", "--paginate", "--slurp", f"repos/{repo}/issues/{n}/comments").stdout):
        for c in page:
            if (c.get("user") or {}).get("login") == BOT and MARK in (c.get("body") or ""):
                return c
    return None


def say(repo: str, n: int, body: str) -> None:
    old = bot_comment(repo, n)
    if old and old.get("body") == body:
        return
    if old:
        gh("api", "-X", "PATCH", f"repos/{repo}/issues/comments/{old['id']}", "-f", f"body={body}")
    else:
        gh("api", f"repos/{repo}/issues/{n}/comments", "-f", f"body={body}")


def runs_of(repo: str, pr: dict) -> list:
    return api(f"repos/{repo}/actions/runs?head_sha={pr['head']['sha']}&event=pull_request&per_page=50").get("workflow_runs", [])


def approval(repo: str, pr: dict, runs: list) -> bool:
    """Whether the pull request's head may be published: always for this repository's branches;
    for a fork, when the timeline says so ([`fork_approved`])."""
    if not is_fork(pr, repo):
        return True
    timeline = [e for page in json.loads(gh("api", "--paginate", "--slurp",
                f"repos/{repo}/issues/{pr['number']}/timeline?per_page=100").stdout) for e in page]
    known = {}

    def can_write(login: str | None) -> bool:
        if not login:
            return False
        if login not in known:
            r = gh("api", f"repos/{repo}/collaborators/{login}/permission", check=False)
            known[login] = r.returncode == 0 and json.loads(r.stdout).get("permission") in WRITERS
        return known[login]
    return fork_approved(label_put_on(timeline, can_write), runs, pr)


def release(repo: str, n: int) -> dict | None:
    r = gh("release", "view", tag(n), "--repo", repo, "--json", "body,assets", check=False)
    return json.loads(r.stdout) if r.returncode == 0 else None


def asset_ready(repo: str, n: int, size: int) -> bool:
    got = release(repo, n) or {}
    return any(a["name"] == asset(n) and a.get("size") == size and a.get("state", "uploaded") == "uploaded"
               for a in got.get("assets", []))


def to_fluxer(url: str, payload: dict, message: str | None) -> str | None:
    """Posts (or edits `message`); the post's id, or the old one when Fluxer refused."""
    target = f"{url}/messages/{message}" if message else f"{url}?wait=true"
    req = urllib.request.Request(target, data=json.dumps(payload).encode(), method="PATCH" if message else "POST",
                                 headers={"Content-Type": "application/json", "User-Agent": "fastermp-test-builds"})
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            got = json.loads(r.read() or b"{}")
        return str(got.get("id") or message or "") or None
    except Exception as e:  # The URL holds the webhook's key: never print it.
        print(f"fluxer: {type(e).__name__} {getattr(e, 'code', '')}".rstrip())
        return message


def remove(repo: str, n: int, why: str) -> None:
    if release(repo, n) is not None:
        gh("release", "delete", tag(n), "--repo", repo, "--cleanup-tag", "--yes")
        print(f"removed {tag(n)}: {why}")
    if bot_comment(repo, n):
        say(repo, n, comment(repo, n, None, f"Not published: {why}. Put the `{LABEL}` label on again to publish."))


def publish(repo: str, pr: dict, run: int, approved: bool) -> None:
    n, sha = pr["number"], pr["head"]["sha"]
    old = release(repo, n)
    if old and published_in(old.get("body")) == sha and any(a["name"] == asset(n) for a in old.get("assets", [])):
        say(repo, n, comment(repo, n, sha, "Published: testers can download it with no GitHub sign-in."))
        print(f"{tag(n)} is already at {sha[:7]}")
        return
    with tempfile.TemporaryDirectory() as d:
        got = Path(d) / "artifact"
        gh("run", "download", str(run), "--repo", repo, "--name", ARTIFACT, "--dir", str(got))
        zips = list(got.iterdir())
        if len(zips) != 1 or zips[0].suffix != ".zip" or not zips[0].is_file():
            raise ValueError("the artifact should hold one zip")
        programs = check_zip(zips[0], pr)
        out = Path(d) / asset(n)
        tester_zip(out, programs, build_txt(repo, pr, run))
        size = out.stat().st_size
        # Right before the download goes up: still labelled, still this commit.
        pr = live(repo, n)
        why = still(pr, sha, approved, repo)
        if why:
            print(f"not published: {why}")
            return
        text = Path(d) / "notes.md"
        text.write_text(notes(repo, pr, fluxer_in(old and old.get("body"))), encoding="utf-8")
        if old is None:
            target = sha if not is_fork(pr, repo) else pr["base"]["sha"]
            gh("release", "create", tag(n), str(out), "--repo", repo, "--prerelease", "--latest=false",
               "--target", target, "--title", f"Test build: PR #{n}", "--notes-file", str(text))
        else:
            gh("release", "upload", tag(n), str(out), "--repo", repo, "--clobber")
            gh("release", "edit", tag(n), "--repo", repo, "--prerelease", "--latest=false", "--notes-file", str(text))
        if not asset_ready(repo, n, size):
            raise RuntimeError("the download isn't up as uploaded: nothing announced")
        # The label may have come off while it went up: then it comes down again, unannounced.
        pr = live(repo, n)
        why = still(pr, sha, approved, repo)
        if why:
            remove(repo, n, why)
            return
        url = os.environ.get("FLUXER_WEBHOOK", "").strip()
        if url:
            flux = to_fluxer(url, fluxer_post(repo, pr), fluxer_in(old and old.get("body")))
            text.write_text(notes(repo, pr, flux), encoding="utf-8")
            gh("release", "edit", tag(n), "--repo", repo, "--notes-file", str(text))
    say(repo, n, comment(repo, n, sha, "Published: testers can download it with no GitHub sign-in."))
    print(f"published {tag(n)} at {sha[:7]}")


def reconcile(repo: str, n: int) -> None:
    pr = live(repo, n)
    runs = runs_of(repo, pr) if pr.get("state") == "open" else []
    approved = pr.get("state") == "open" and approval(repo, pr, runs)
    run = pick_run(runs, pr, repo)
    what, why = desired(pr, approved, repo, run)
    print(f"#{n}: {what} ({why})")
    if what == "remove":
        remove(repo, n, why)
    elif what == "publish":
        publish(repo, pr, run, approved)
    elif LABEL in {label["name"] for label in pr.get("labels", [])} and not published_in((release(repo, n) or {}).get("body")):
        say(repo, n, comment(repo, n, None, f"Commit `{pr['head']['sha'][:7]}` isn't published yet: {why}."))


def main(mode: str) -> int:
    repo = os.environ["GITHUB_REPOSITORY"]
    if mode == "reconcile":
        reconcile(repo, int(os.environ["PR"]))
        return 0
    payload = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    what = resolve(os.environ["GITHUB_EVENT_NAME"], payload)
    n = what.get("pr")
    if "sha" in what:
        # A fork's run names no pull request: the one at this head, open or just closed.
        found = [p["number"] for p in api(f"repos/{repo}/pulls?state=all&sort=updated&direction=desc&per_page=50")
                 if p["head"]["sha"] == what["sha"] and (p["head"].get("repo") or {}).get("full_name") == what["head_repo"]]
        n = found[0] if len(found) == 1 else None
    if n is None:
        print(f"skip: {what.get('skip', 'no single pull request at this commit')}")
        return 0
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as f:
            f.write(f"pr={n}\n")
    print(f"pr={n}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else "resolve"))

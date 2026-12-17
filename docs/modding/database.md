# Server resource database

No extra service. A started resource with a lowercase ASCII name (letters, numbers, _ or -) gets data/db/name.db beside the configuration on its first call. Keep the data directory private on a local disk, with no links. Stop the server before opening a live file elsewhere. SQLite uses WAL and synchronous FULL. Keep the file, -wal and -shm together after interruptions. For a backup, stop cleanly before copying the database directory. A corrupt file or uncertain commit is quarantined: preserve the files, check storage, reconcile the row and restart the server. An error never triggers automatic file deletion. Stop and investigate before retrying an uncertain commit.

Optional server.toml defaults:
```toml
[database]
enabled=true
daily_backup=true
rows=1000
bytes=1048576
sql=16384
values=250
statements=64
run_ms=2000
wait_ms=5000
open=64
file_bytes=1073741824
[database.groups]
# economy=["bank","shops"]  # shared group.economy.db; no data migrated
```
Requests during initial load are staged in order until activation. Failed startup discards them. Submit final saves directly in resource_stopping: accepted writes continue after stop, but callbacks and scheduled threads do not. Shutdown waits up to ten seconds for all four queues and cancels an automatic restart on timeout. Keep saves small. Each file always uses the same worker; files on one worker share FIFO order. Each worker keeps eight recent connections. The global limit is 128 jobs and each resource can queue up to 64. Callback dispatch has a shared two-millisecond soft budget, checked between callbacks. SQL errors show the first 80 characters: bind sensitive values, do not paste them into SQL. json_extract works; virtual tables such as json_each are disabled. All calls receive (result,error); nil on error, db.NULL for SQL NULL. Large signed integers over the exact Luau range come back as decimal strings; bind decimal strings to INTEGER columns. No blobs. Choose distinct column names. db.one and db.scalar expect at most one row. db.insert is for plain rowid inserts only.
```lua
db.run("CREATE TABLE IF NOT EXISTS wallets(id TEXT PRIMARY KEY, cash INTEGER)", function(_,err) print(err) end)
db.run("INSERT INTO wallets VALUES(?,?) ON CONFLICT(id) DO UPDATE SET cash=excluded.cash", {"demo",30}, print)
db.scalar("SELECT SUM(cash) FROM wallets", print)
db.all("SELECT plate FROM garage WHERE owner=@p", {p="demo"}, print)
db.insert("INSERT INTO shop_log(body) VALUES(?)", {"sale"}, print)
```
Create garage and shop_log tables before the last two examples. Bind player input rather than constructing SQL. The script is responsible for checking player identity and zone again at callback time. No bank ledger or KVP changes.

Transactions accept a dense array of SQL strings or {query=...,values={...}} tables, and call back with true or false and an optional error. A failed statement rolls the whole list back when the private connection closes. No manually supplied transaction control. run_ms is the time for the whole list, not for each statement.
Use db.thread(function() local v,e=db.scalar.await("SELECT 1"); print(v,e) end) in native server resources, or use CreateThread with FiveM scripts. Await resumes with the remaining budget. Recheck the original player before sending responses.

FiveM: MySQL.ready schedules a server thread. MySQL.query.await("SELECT * FROM garage WHERE owner=?", {id}) returns rows. MySQL.Async.fetchAll(sql,args,callback) and exports.oxmysql:query(sql,args,callback) use the same resource file. Optional MySQL.lua library lines require no install. MySQL.single and scalar use the first row; scalar uses the first column. Missing binds are NULL and NULL fields become nil. MySQL.execute and exports.oxmysql:execute alias query. Raw selects return rows. Prepare unwraps a single row and then its single column. Multiple parameter sets are sequential, not atomic; use transaction for all-or-nothing. Database time is not CPU time, and the script keeps its remaining budget on resume.
Copy examples/notes into the server resources directory. Use /note add hello, restart, then /note list. Notes require a player key. Do not store secrets: server operators have access.

## PostgreSQL instead of SQLite files

For an owner who already runs PostgreSQL, or wants its tools. Without `url`, nothing changes.
```toml
[database]
url="postgres://sixm:password@localhost/sixm"
# ca="authority.pem"  # when the server's certificate is not from a public authority
```
The role in `url` needs the database and the right to make roles: `CREATE ROLE sixm LOGIN CREATEROLE PASSWORD '...'` and `CREATE DATABASE sixm OWNER sixm`. Each resource gets a schema (`res_name`, or `group_name` for a group) and a role that reaches only that schema. To a server on another machine the connection is always TLS with a checked certificate, unless the address ends in `?sslmode=disable`. An address that can't be used disables the database; FasterMP never falls back to files. No existing data is moved.

The `db` calls, their callbacks and the limits are the same, except `file_bytes`: PostgreSQL's owner sets the space. SQL is PostgreSQL's, so a resource for both asks `db.dialect` (`"sqlite"` or `"postgres"`). What differs:

- Parameters may be `?`, `?1`, `:name`, `@name` or `$1`, one kind at a time. Write `??` for the jsonb operator `?`.
- `db.insert` answers the first column of `RETURNING`. Without it, one new row answers the last number a counter gave, and several rows are refused.
- A `boolean` reads as true or false, `numeric` as a number (cast it to text to keep every digit), times as UTC text, `json` as text. Cast arrays and other types to text.
- `SELECT`, `WITH`, `VALUES`, `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `TRUNCATE`, and `CREATE`, `ALTER` and `DROP` for tables and indexes. No views, functions, `SET` or `DO`.
- A script can read the names of other schemas and tables in PostgreSQL's catalogue, not their rows.
- MySQL names (`MySQL.*`, `oxmysql`) answer an error.
- The `db` console commands and daily backups are for SQLite files. Back up with `pg_dump`.

## Porting MySQL statements

Only MySQL names translate SQL. Native db calls keep SQLite syntax. The translator runs on the file worker and all generated indexes share the original transaction and authorizer. Use one statement per call or a transaction list; pass data as bindings. Backtick identifiers and string literals are preserved. MySQL text accepts escaped quotes, backslash, newline, carriage return, tab and escaped percent or underscore (including literal LIKE patterns). NUL and unknown escapes are refused. Prefer bindings. Native db calls do not decode MySQL escapes.

Supported forms include integer widths, single-column AUTO_INCREMENT primary keys, text types, ENUM checks, DECIMAL, common UTF-8 table options, named KEY and UNIQUE KEY, INSERT IGNORE, REPLACE INTO, ON DUPLICATE KEY UPDATE with VALUES(column), common date functions, CONCAT, IF, IFNULL, RAND and LIMIT offset,count. Index names are scoped by table for MySQL calls. Drop them with DROP INDEX name ON table. Text defaults to ASCII NOCASE, not full Unicode folding. DECIMAL uses SQLite numeric affinity, not fixed-point arithmetic. Store money as integer minor units. Timestamps use UTC. Multi-unique upserts and INSERT IGNORE follow SQLite conflict rules, not all MySQL warnings or affected-row conventions.

Ordinary index prefixes are widened to full-column indexes. Set automatic update times explicitly. ALTER TABLE MODIFY and CHANGE require a deliberate rebuild and are not supported yet. ESX and QBCore still require non-database APIs.

### What MySQL has and FasterMP does not

| MySQL feature | FasterMP behaviour |
| --- | --- |
| Native temporal values | DATETIME and TIMESTAMP use UTC text on disk. Direct columns through MySQL names give milliseconds since 1970, with fractional precision truncated to milliseconds. Invalid timestamps are errors. No timezone database. |
| Automatic timestamp updates | ON UPDATE CURRENT_TIMESTAMP is accepted with a warning, not applied. Write SET changed = NOW() yourself. |
| Native boolean results | Direct BOOLEAN and TINYINT(1) columns through MySQL names give false for integer zero and true for nonzero integers. Other types and computed expressions are not guessed. Older tables declared INTEGER need an explicit migration. Native db calls still read numbers and text. |
| Character sets and storage engines | Quoted UTF-8 and latin1 options and common ROW_FORMAT settings are accepted as metadata only. Input must be UTF-8. NOCASE only folds ASCII. |
| Prefix and full-text indexes | Ordinary prefixes use whole columns. Unique prefixes and FULLTEXT are refused. |
| Multi-table or offset-limited changes | LIMIT on UPDATE or DELETE needs a single unaliased table with an unshadowed rowid. Use nonnegative integer limits and ORDER BY to choose rows. |
| Session insert identity | Use MySQL.insert, not LAST_INSERT_ID(). Several rows in one insert give the first new id, no new row gives 0. TRUNCATE deletes rows and resets the automatic counter within the transaction. |
| MySQL JSON types | JSON_UNQUOTE uses SQLite scalar semantics: JSON booleans and null extracted by SQLite are not MySQL JSON objects. |

ADD COLUMN IF NOT EXISTS checks the current table inside the same transaction. Multiple ADD clauses succeed together or roll back. SQLite restrictions on adding columns, constraints and defaults still apply.

## Local owner console only

These commands come from server stdin, not chat, resource commands or execute(). Jobs queue on the same worker as the resource. Queued is not success: check the server log. A long job can delay scripts sharing that worker. Restore and import require every affected resource to be stopped. Type each stop command shown on refusal. Wait for success before restarting: a new start is refused until maintenance finishes, including for every member of a shared group. Earlier accepted saves finish first.

- `db list`: logical size including committed WAL pages, file and table names and age of the latest published backup (file modification time, not a new integrity check). Use the resource name without .db, or group.economy for a group. A member name always addresses its configured group.
- `db backup [name]`: online SQLite backup of one database or all, each independently. Find the printed filename under data/backups/FILE.db/. `db export <name>` writes an equivalent standalone SQLite file under data/export/FILE.db/, not a MySQL text dump.
- `db restore <name> <snapshot.db>`: only a verified snapshot for this existing file in its own backup folder. A successful restore replaces its contents. Restore and import retain a checked before- snapshot of existing data first. No cross-file restore, no automatic retry after failure. Inspect before- snapshots if interrupted.
- `db import <resource> notes.sql`: use a lowercase simple filename in data/import. A dedicated thread starts after older saves and retains the exclusive lease. Same-file list/backup can report busy; other files continue. Read the log for progress. Never edit a dump during import: two passes over the same handle compare SHA-256 hashes before commit. A file that drops a table and stops before making it again, or that would leave a filled table empty, is refused as incomplete; fewer rows than before are said in the log. Rows that point at a table have to find their row in the new one. A refused import can leave an empty new database, not partial rows.
- UTF-8 MySQL exports up to 256 MiB, up to 8 MiB per statement including merged definitions, 64 MiB planning metadata budget. Split unusually dense statements above 1,048,576 tokens (131,072 for schema definitions). No script statement count or 2-second timer. Existing file quota, SQLite constraints and authorization still apply. Test first with a disposable copy. Trusted exports only: DROP TABLE IF EXISTS and REPLACE can remove old data. Keep the before- snapshot until verified.
- Import accepts CREATE TABLE and ordinary indexes, INSERT and REPLACE, no bind markers. A later ADD PRIMARY KEY, ADD KEY or matching integer MODIFY with AUTO_INCREMENT and a starting counter can be folded into the corresponding new table. Ordinary ALTER statements, ambiguous or unmatched changes fail the entire import. Session SET, USE, LOCK/UNLOCK TABLES, START TRANSACTION, COMMIT, CREATE DATABASE and comments (including version comments) are skipped and counted. No custom delimiters, stored routines or switching SQL modes. All rows apply together, or roll back on failure. An uncertain commit requires manual reconciliation.

Daily online snapshots run once per UTC day per file (checked each minute). They have a thread of their own with low priority and a reading connection of their own, so scripts go on reading and saving meanwhile; one file is copied at a time. The write-ahead file next to the database can grow until the copy is done. A restore, an import or a stop of the server ends a running copy; a single disk operation can still delay a stop. Keep seven verified day- snapshots (damaged files are retained for inspection); manual, exported and before- files are never rotated. Set daily_backup=false under [database] to disable automatic backups. Budget disk space for snapshots. Keep all directories private and local on a filesystem supporting hard links or a non-replacing rename (Windows and Linux fallback for FAT and exFAT). The backup folder is trusted, not signed: never move a foreign file into it. Do not edit backups or place unrelated files there. Partial files after an interrupted backup are not restore candidates. Only copy files yourself while the server is stopped.

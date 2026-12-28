# PicoAlbum · An Ultra-Light LAN Album — Design & Implementation

> **An ultra-light home album that turns old hardware into treasure.** A dusty old ARM box — no database, no always-on backend — just receives the pure-static output that Rust computed at build time, and it becomes a family album you can flip through on your LAN: automatic captioning, a tag cloud, a map, a timeline, collections, plus user annotations with author names and "+1"s. Browsing is nothing but serving static files.

---

## Contents

1. [Design Philosophy](#1-design-philosophy)
2. [Architecture](#2-architecture)
3. [Build Pipeline](#3-build-pipeline)
4. [Modules](#4-modules)
5. [Key Techniques](#5-key-techniques)
6. [User Annotation System](#6-user-annotation-system)
7. [The Story Behind This Project](#7-the-story-behind-this-project)
8. [Build & Run](#8-build--run)
9. [Directory Layout](#9-directory-layout)
10. [Trade-offs & Limitations](#10-trade-offs--limitations)

---

## 1. Design Philosophy

- **Ultra-light**: no web framework, no runtime backend, no always-on database. The output is just HTML + CSS + JS + thumbnails + web-friendly videos — any static server (nginx / SMB / object storage) can host it.
- **Heavy at build time, light at runtime**: scanning, thumbnailing, video transcoding, VLM captioning and page rendering all happen once, up front, in Rust. At runtime it only serves files.
- **Incremental, idempotent, resumable**: the pipeline is split into independent stages (`scan → meta → thumbs → webvideo → caption → render`). Each stage works out what is still missing and can resume after an interruption without repeating work.
- **Your data stays yours**: media lives on your own NAS; no cloud album service is involved. Moving machine or domain is just copying files.

## 2. Architecture

```
              ┌──────────────────────────────────────────────┐
   media      │  Build time (Rust CLI, runs on any machine)   │
 photos/videos→│  scan → meta → thumbs → webvideo → caption   │
              │         → render                             │
              └────────────────────┬─────────────────────────┘
                                   │ produces
                                   ▼
              ┌──────────────────────────────────────────────┐
              │  Pure-static site: HTML + CSS + JS + thumbs   │
              │  + videos (home / timeline / tags / map / …)  │
              └────────────────────┬─────────────────────────┘
                                   │ hosted (any static server)
                                   ▼
                               ┌─────────┐   the only write path
                               │ Browser │ ⇄ annot.cgi (annotations)
                               └─────────┘
```

- The browsing path is **read-only**: static files.
- The only thing that "writes" is a few dozen lines of CGI that handle user annotations.

## 3. Build Pipeline

Subcommands of the Rust binary (each can run alone and resume):

| Subcommand | What it does |
|---|---|
| `scan` | Recursively scan media sources, skip junk dirs, key = `source/relative-path`, write into SQLite |
| `meta` | Extract EXIF / GPS / taken-at / camera / dimensions / duration / screenshot flag |
| `thumbs` | Generate thumbnails (320 / 1280 by default) |
| `webvideo` | Convert videos into browser-playable web MP4s (lossless remux when possible, transcode otherwise) |
| `caption` | Call the vision model to produce a one-line description + keywords (batched, concurrent, resumable) |
| `render` | Render the full static site (home / timeline / tag cloud / map / collections / viewer) |
| `build` | `scan + meta + thumbs + webvideo + render` |
| `publish` | Push the site to a target (rsync/SSH, etc.) |

> SQLite is used **only at build time** and never ships. A media key is the first 8 bytes of `sha256(source/relative-path)` → 16 hex chars: stable and consistent across machines.

> Face detection and clustering are not Rust subcommands: they are standalone Python scripts in `scripts/faces/` that read `cache/album.db` and the 1280 thumbnails and write back to the `faces` / `persons` tables (see §5).

## 4. Modules

```
src/
├── main.rs      CLI subcommands
├── config.rs    TOML config (sources, thumbnail spec, site dir/URL)
├── db.rs        SQLite schema and queries (media + tags tables)
├── scan.rs      scanning, filtering, keying, DB writes
├── meta.rs      EXIF / GPS / time / dimension extraction
├── thumbs.rs    thumbnails via sips (images) and ffmpeg (videos)
├── webvideo.rs  web video: remux h264, else transcode to 720p h264+aac
├── caption.rs   vision-model captioning (concurrent, batched, retried, streamed to disk)
├── geo.rs       city-centroid table (GeoNames) for "city → coordinates"
├── render.rs    static-site rendering (shell, timeline, tag cloud, map, collections, viewer)
└── util.rs      hashing / path helpers
```

## 5. Key Techniques

**Media key & de-duplication**
- `key = sha256(source + "/" + relative-path)`, first 8 bytes. The same file gets the same key across directories/machines, so it is naturally de-duplicable and linkable.

**Thumbnails (`thumbs.rs`)**
- Images go through system `sips` (fast, light); videos through `ffmpeg` frame extraction. Two sizes, 320 (wall) and 1280 (viewer), stored in two-level folders by key.

**Web videos (`webvideo.rs`)**
- Already mp4/m4v + h264/avc1 → the browser plays it directly, **no copy** (saves space).
- h264 but not huge → `-c copy` remux into a new container (seconds, lossless).
- Anything else (HEVC, etc.) → transcode to 720p h264 + aac.

**Vision captioning (`caption.rs`)**
- Talks to an OpenAI-compatible chat endpoint; photos are sent as the 1280 thumbnail, videos as the web MP4 (native `video_url`).
- The prompt forces the model to **output JSON only**: `{"desc":"one-line Chinese description","tags":["3-6 Chinese keywords"]}`.
- Turning reasoning off (`reasoning_effort: off`) speeds it up a lot and lowers the failure rate; concurrency + batching + exponential-backoff retries.
- **Streams to disk**: a dedicated writer thread holds its own connection and commits in small batches, so a crash mid-batch loses at most the current batch, never the whole run.

**Tag cloud / map / timeline (`render.rs`)**
- The tag cloud counts tag frequency across the library; the cloud shows the top N, the rest live as chips in the viewer.
- Map: real coordinates when GPS exists; otherwise a city-level centroid from GeoNames (marked "inferred").
- The timeline is sliced by year/month; each page exposes a `list.json` the viewer fetches on demand.

**Viewer (`assets/app.js`)**
- Vanilla JS, no framework. Images use thumbnail → original fallback; videos prefer the web version. Arrow keys ← → navigate, Esc goes back.
- List pages filter in the browser only (the index is baked into JSON at build time).

**Face detection / clustering / merging (`scripts/faces/`, Python)**
- `detect.py`: insightface `buffalo_l` (SCRFD `det_10g` + ArcFace `w600k_r50`) over the 1280 thumbnails; stores each face's 512-dim embedding in the `faces` table (`face_done` tracks processed keys, so it resumes).
- `cluster.py`: normalise embeddings → cosine similarity graph at a threshold (chunked matmul) → connected components = one person; writes `persons` ordered by photo count and saves a 200×200 cover crop to `site/faces/<id>.jpg`.
- `merge.py`: merges same-name (or `--pairs` explicit) persons into one: rewrites `faces.person_id`, recomputes counts/cover, drops the old rows. Re-running clustering changes person ids, so name/merge after the final clustering run.
- Pages: `/f/` people wall (avatar + count + "✏️ 标注" button) and `/f/<id>/` all photos of that person; the viewer shows a "👤 人物" chip on photos.

**Person naming and the relationship graph (`pname.cgi` / `rel.cgi`)**
- `pname.cgi`: reads/writes `person_names.jsonl` (`{"id":1,"name":"Alex"}`, overwrite by id); the `/f/` page prompts for a name and POSTs it; `render` pulls it over loopback to override `persons.name`.
- Relationship graph `/r/`: `render` aggregates `faces` per `media_id` and counts co-occurrence of person pairs (deduped per photo, so no self-loops), writing `site/r/graph.json` (nodes + weighted edges).
- The page draws a canvas force-directed graph (node size ∝ photo count, edge width ∝ co-occurrence), with zoom / pan / drag / search / reset; clicking a person opens `/f/<id>/`.
- Every avatar has a checkbox at its top-right: checking it keeps only that person and everyone within the chosen degree (toolbar dropdown: 1 / 2 / 3 hops / all; multi-select, click again to clear, reset clears all).
- Clicking an edge prompts for a free-text relation (undirected, e.g. "parent-child", "friends") and `rel.cgi` writes `person_relations.jsonl` (`{"a":1,"b":3,"rel":"family"}`, `a<b`, overwrite per pair, empty text deletes).
- `rel.cgi` only accepts `{"a":<int>,"b":<int>,"rel":"<text>"}` with `a<b`; it removes the old row for the pair before appending and uses `mktemp` + atomic `mv`.

**Playback / on-this-day / digital photo-frame mode (`app.js` + `pad.js`)**
- The viewer's bottom bar has `▶ 播放` (play) and `顺序 / 🔀 随机` (sequential / shuffle): photos advance every 3 s, videos advance when they end; shuffle walks a shuffled order once per round.
- On-this-day: render pre-builds `onthisday/day/<MM>-<DD>/` and `onthisday/month/<YYYY>-<MM>/` collections; `/onthisday/` and `onthisday/month/<MM>/` use the browser's current date to show links (past months exclude the current year). The home "往年今日" block uses today; the viewer's "往年今日" link uses the **current photo's own date**.
- Digital photo-frame mode (old Android tablet on a desk): `assets/pad.js` is a **pure ES5** script that does not depend on `app.js` (old browsers only accept `var`/`function`/`XMLHttpRequest`). Home top cards: clock (opens `/clock/` fullscreen clock with two modes: clock, or calendar+clock), play (opens `/frame/` fullscreen random player built from the `random/index.json` month-shard manifest: auto/prev/next, rotate, mute, fullscreen), weather (`navigator.geolocation` → `ipapi.co` fallback → Open-Meteo, no API key).
- A `@media(max-width:720px)` layout covers the 600×1024 portrait tablet; in landscape the bottom control bars are single-line floating pill toolbars that never wrap or overflow.

## 6. User Annotation System

A pure-static site's biggest problem is that it "can't write". PicoAlbum solves it with **a tiny CGI + an append-style JSONL file**, keeping browsing fully read-only.

**Data model** (one record per photo, source of truth on the server in `annotations.jsonl`):
```json
{"key":"<16-hex>","ts":"2026-01-01T12:00:00+0800","user":"Alex","note":"example note","tags":["example"],"plus1":["Sam"]}
```

**Write path (`annot.cgi`, shell / lighttpd mod_cgi)**
- New annotation: the server injects the timestamp `ts` (more trustworthy than a client clock).
- "+1": the frontend adds the current username to `plus1` and re-submits the whole record; `ts` is preserved.
- Overwrite style: each photo keeps only the latest annotation (enough for a family; no version history).

**Frontend (`assets/app.js`)**
- A **username is required** when annotating (any string); it is saved to `localStorage` on first entry and auto-filled afterwards.
- Under a photo: `📝 author · time: content` + `👍 N (voters) [+1]`; if you already voted, it shows "Agreed (click to undo)".
- User tags merge into the tag cloud / collections (render pulls `annotations.jsonl` over a local loopback and merges).

> The same pattern powers `pname.cgi` (person naming, `person_names.jsonl`) and `rel.cgi` (person relations, `person_relations.jsonl`).

**Hardening (because it is a publicly POST-able surface)**
- `key` must be exactly **16 hex chars** (blocks `.*` / `&` / `/` injection that could wipe the store or write broken JSON).
- A re-submission carrying `ts` must have a **valid ISO timestamp**, otherwise it is rejected (blocks stored XSS that would smuggle HTML/script into `ts`).
- Overwrite uses fixed-string matching (`grep -F`) and checks exit codes so a failed read never overwrites; temp files use `mktemp` in the same directory + atomic `mv` (no concurrent loss / half-reads).
- The frontend HTML-escapes **every** displayed field and only accepts ISO timestamps.

## 7. The Story Behind This Project

This project started with something very simple: **a very old machine that could no longer run today's mainstream album software.**

Mainstream photo managers tend to keep a pile of things running in the background — a database, a thumbnail service, face/scene indexing, periodic rebuild tasks. They need sustained CPU, memory and disk I/O. On that old box that barely boots and whose fan is always at full blast, smooth browsing was out of the question; even starting the indexing could bring it to its knees.

So came the first turn: **move all the heavy work to build time and make the output pure static.** Thumbnails, video transcoding, captioning and page rendering are all computed once on a more capable machine; what lands on disk is just HTML/CSS/JS + images + videos. At browse time that old machine (or any weak device, an SMB share, a cheap object store) only has to "serve files" — no database, no background process, no indexing service. That is the "static album".

But static means "can view, cannot write". You flip to an old photo and want to jot down "who this is, where, what happened" — yet there is nowhere to write. So came the second evolution: add a very small **annotation CGI** next to the static site — no framework, a few dozen lines of script that read/write user annotations (who, when, what, plus other people's "+1"s) into a small append-style file. Browsing stays fully read-only, still hosted on the old machine; only the narrow "write annotation" path goes through this CGI. That is the evolution from "static album" to "static album + simple annotations".

**What this "static + simple annotations" combo grew into**
- About **116k media items** (mostly photos + some videos), spanning **20+ years**, organized by year/month.
- Material came from several early external drives, cloud-synced content, and a handful of phone/tablet backups.
- A 35B-class vision-language model on a single consumer GPU auto-generated Chinese descriptions and keywords for ~**110k photos** + **several thousand videos**; photo throughput ~**2.7 items/s**, videos slower (they need decoding/sampling).
- Output: ~**55k tags**; ~**36k map points** (real GPS + inferred city centroids); a site of tens of GB, hosted on a local NAS and browsed over the LAN.
- Hardware split: a local NAS (stores media, serves the static site) + a GPU workstation (captioning) + a laptop (runs the Rust build tool, writing output to the NAS over a mount).

**Hard-won lessons**
- Large-scale captioning must balance throughput and stability: turn reasoning off, cap concurrency, and stream to disk from a dedicated writer thread.
- Inference gateways often have request-body and decode limits: very large / high-frame-rate videos must be transcoded first, or fed to the model as a low-frame-rate "proxy clip" and then swapped back.
- Keep the runtime write path as small as possible: exactly one annotation CGI, everything else pure static.

## 8. Build & Run

```bash
# deps: Rust, ffmpeg, sips (macOS); captioning needs an OpenAI-compatible model service
cargo build --release

# prepare a TOML config: media sources, NAS root, site dir/URL, thumbnail spec
./target/release/picoalbum scan
./target/release/picoalbum meta
./target/release/picoalbum thumbs
./target/release/picoalbum webvideo
./target/release/picoalbum caption --api http://<model-service>/v1
./target/release/picoalbum render

# publish site/ to any static server; put annot.cgi next to the site root (writable dir)
```

**Tests**
```bash
node --test tests/annot_core_test.js      # frontend pure logic (username / +1 toggle / time formatting)
sh        tests/annot_cgi_test.sh         # annotation CGI (ts injection / +1 preservation / injection & XSS guards)
node --test tests/graph_core_test.js      # graph pure logic (rel key / relations parsing / point-to-segment distance / edge picking)
sh        tests/rel_cgi_test.sh           # relation CGI (dedupe / delete / invalid input rejected)
node --test tests/pad_core_test.js        # frame pure logic (clock/date labels, weather text, weighted shard pick, shuffle; ES5 syntax check)
```

## 9. Directory Layout

```
lightweight-album/
├── README.md          (Chinese)
├── README.en.md       (this English file)
├── Cargo.toml / Cargo.lock
├── src/               Rust builder (11 modules)
├── assets/            app.js (viewer + annotations + graph + on-this-day), pad.js (ES5 photo frame / clock / random player), app.css; leaflet.* is third-party (map, BSD-licensed)
├── scripts/           caption/transcode helper scripts (proxy clips, batch re-encode, etc.); faces/ = face detect/cluster/merge scripts
├── annot.cgi          annotation read/write CGI (deploy next to the site root)
├── pname.cgi          person naming CGI
├── rel.cgi            person relation annotation CGI
└── tests/             annot_cgi_test.sh, annot_core_test.js, rel_cgi_test.sh, graph_core_test.js, pad_core_test.js
```

> This directory is a **sanitized snapshot**: paths, IPs and accounts have been replaced with placeholders (`/mnt/nas`, `nas.local`, example names). `assets/leaflet.*` is a third-party open-source library, bundled under its own license.

## 10. Trade-offs & Limitations

- **Annotations are overwrite-style**: one per photo, re-annotating replaces the old one; no version history.
- **No authentication**: annotations use any username — an honor system for family / small circles; "+1" is de-duplicated per username.
- **Static search**: the index is baked into JSON at build time and filtered in the browser; much larger scales would need sharding.
- **Video policy**: only shorter clips are folded into the album; long videos get a placeholder and are skipped.
- **SQLite is build-time only**: the output has zero database dependency.

---

*This document records the evolution of a real, in-use family album project.*

Developed by **Teamx** · <https://teamx.beer>

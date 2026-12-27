#!/usr/bin/env python3
"""人脸检测 + 特征提取 → album.db (faces / face_done 表)

用 insightface buffalo_l（SCRFD det_10g + ArcFace w600k_r50），读 site/thumbs 的 1280 缩略图。
可断点续跑：face_done 表记录已处理的 key。
"""
import argparse, os, sqlite3, time
from multiprocessing import Pool

BASE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DB_PATH = os.path.join(BASE, "cache", "album.db")
THUMB_DIR = os.path.join(BASE, "site", "thumbs")

_APP = None


def _app():
    global _APP
    if _APP is None:
        from insightface.app import FaceAnalysis
        _APP = FaceAnalysis(
            name="buffalo_l", root=os.path.expanduser("~/.insightface"),
            allowed_modules=["detection", "recognition"])
        _APP.prepare(ctx_id=0, det_size=(640, 640))
    return _APP


def work(key):
    import cv2
    p = os.path.join(THUMB_DIR, key[:2], key + "_1280.jpg")
    img = cv2.imread(p)
    if img is None:
        return key, []
    faces = _app().get(img)
    out = []
    for f in faces:
        x1, y1, x2, y2 = [float(v) for v in f.bbox]
        out.append((x1, y1, x2, y2, float(f.det_score),
                    f.normed_embedding.astype("float16").tobytes()))
    return key, out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--only", choices=["photo", "video", "all"], default="all")
    a = ap.parse_args()

    conn = sqlite3.connect(DB_PATH)
    conn.execute("""CREATE TABLE IF NOT EXISTS faces(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        media_id INTEGER, key TEXT NOT NULL,
        x1 REAL, y1 REAL, x2 REAL, y2 REAL, score REAL,
        emb BLOB, person_id INTEGER)""")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_faces_key ON faces(key)")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_faces_person ON faces(person_id)")
    conn.execute("CREATE TABLE IF NOT EXISTS face_done(key TEXT PRIMARY KEY)")
    conn.commit()

    q = "SELECT key FROM media WHERE broken=0"
    if a.only != "all":
        q += f" AND kind='{a.only}'"
    keys = [r[0] for r in conn.execute(q)]
    done = set(r[0] for r in conn.execute("SELECT key FROM face_done"))
    todo = [k for k in keys if k not in done]
    if a.limit:
        todo = todo[:a.limit]
    print(f"总 {len(keys)}, 已做 {len(done)}, 待做 {len(todo)}", flush=True)

    key2id = dict(conn.execute("SELECT key, id FROM media"))
    t0 = time.time()
    n = nf = 0
    with Pool(a.workers) as pool:
        for key, faces in pool.imap_unordered(work, todo, chunksize=8):
            if faces:
                conn.executemany(
                    "INSERT INTO faces(media_id,key,x1,y1,x2,y2,score,emb) VALUES(?,?,?,?,?,?,?,?)",
                    [(key2id.get(key), key, x1, y1, x2, y2, sc, emb)
                     for x1, y1, x2, y2, sc, emb in faces])
                nf += len(faces)
            conn.execute("INSERT OR IGNORE INTO face_done(key) VALUES(?)", (key,))
            n += 1
            if n % 500 == 0:
                conn.commit()
                el = time.time() - t0
                print(f"  {n}/{len(todo)} · {n/el:.1f} img/s · faces {nf}", flush=True)
    conn.commit()
    print(f"DONE {n} images, {nf} faces, {time.time()-t0:.0f}s", flush=True)


if __name__ == "__main__":
    main()

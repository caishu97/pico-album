#!/usr/bin/env python3
"""人脸特征聚类（相似图 + 连通分量）→ persons 表 + faces.person_id + site/faces/<pid>.jpg"""
import argparse, os, sqlite3
import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

BASE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DB_PATH = os.path.join(BASE, "cache", "album.db")
THUMB_DIR = os.path.join(BASE, "site", "thumbs")
FACE_DIR = os.path.join(BASE, "site", "faces")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--thr", type=float, default=0.65)        # 相似边阈值（cosine）
    ap.add_argument("--min-photos", type=int, default=2)      # 进「人物」页的最少照片数
    ap.add_argument("--min-size", type=float, default=16.0)   # 跳过太小人脸(px, 1280 缩略图坐标)
    ap.add_argument("--top", type=int, default=200)           # 仅保留最大的 N 个人物（0=全部）
    ap.add_argument("--db", default=DB_PATH)
    a = ap.parse_args()

    conn = sqlite3.connect(a.db, timeout=60)
    rows = conn.execute("SELECT id,key,emb,score,x1,y1,x2,y2,media_id FROM faces ORDER BY id").fetchall()
    print("faces:", len(rows))
    ids = np.array([r[0] for r in rows], np.int64)
    keys = [r[1] for r in rows]
    emb = np.stack([np.frombuffer(r[2], dtype=np.float16).astype(np.float32) for r in rows])
    emb /= np.maximum(np.linalg.norm(emb, axis=1, keepdims=True), 1e-9)
    score = np.array([r[3] for r in rows], np.float32)
    x1 = np.array([r[4] for r in rows], np.float32); y1 = np.array([r[5] for r in rows], np.float32)
    x2 = np.array([r[6] for r in rows], np.float32); y2 = np.array([r[7] for r in rows], np.float32)
    media_id = np.array([r[8] for r in rows], np.int64)
    w = x2 - x1; h = y2 - y1
    size = np.minimum(w, h)

    keep = np.where((size >= a.min_size) & (score >= 0.5))[0]
    print("keep:", len(keep), "/", len(rows))
    E = emb[keep]
    n = len(E)

    # 相似图（cosine >= thr，i<j）
    chunk = max(256, min(4096, int(2e8 // max(n, 1))))
    print('chunk:', chunk)
    I = []; J = []
    for s in range(0, n, chunk):
        sims = E[s:s + chunk] @ E.T
        ii, jj = np.where(sims >= a.thr)
        mask = (s + ii) < jj
        I.append(s + ii[mask]); J.append(jj[mask])
    I = np.concatenate(I) if I else np.zeros(0, np.int64)
    J = np.concatenate(J) if J else np.zeros(0, np.int64)
    print("edges:", len(I))
    g = coo_matrix((np.ones(len(I), np.int8), (I, J)), shape=(n, n))
    ncomp, lab = connected_components(g, directed=False)
    print("components:", ncomp)

    # 每个簇的照片数（去重 media_id）
    mid = media_id[keep]
    u, c = np.unique(np.stack([lab, mid], axis=1), axis=0, return_counts=True)
    photos_per = np.zeros(ncomp, np.int64)
    np.add.at(photos_per, u[:, 0], 1)

    order = sorted(range(ncomp), key=lambda c_: -photos_per[c_])
    if a.top:
        order = order[:a.top]

    conn.execute("DROP TABLE IF EXISTS persons")
    conn.execute("""CREATE TABLE persons(
        id INTEGER PRIMARY KEY, name TEXT, faces INTEGER, photos INTEGER,
        cover_face INTEGER, cover_key TEXT,
        x1 REAL, y1 REAL, x2 REAL, y2 REAL)""")
    conn.execute("UPDATE faces SET person_id=NULL")

    os.makedirs(FACE_DIR, exist_ok=True)
    keep_pos = {int(orig): pos for pos, orig in enumerate(keep.tolist())}
    members = {}
    for pos, c_ in enumerate(lab.tolist()):
        members.setdefault(c_, []).append(pos)
    keep_list = keep.tolist()

    out = 0
    upd = []
    for c_ in order:
        if photos_per[c_] < a.min_photos:
            break
        mem = members.get(c_, [])
        if not mem:
            continue
        arr = np.array(mem, np.int32)
        orig = np.array([keep_list[i] for i in mem], np.int32)
        q = score[orig] * np.sqrt(w[orig] * h[orig] + 1e-6)
        bi = int(orig[int(q.argmax())])          # 原始 faces 行号
        pid = out + 1
        cx1, cy1, cx2, cy2 = float(x1[bi]), float(y1[bi]), float(x2[bi]), float(y2[bi])
        conn.execute("INSERT INTO persons(id,name,faces,photos,cover_face,cover_key,x1,y1,x2,y2) VALUES(?,?,?,?,?,?,?,?,?,?)",
                     (pid, f"人物 {pid}", len(mem), int(photos_per[c_]), int(ids[bi]), keys[bi],
                      cx1, cy1, cx2, cy2))
        upd.extend((pid, int(ids[i])) for i in orig.tolist())
        # 封面裁图（从 1280 缩略图裁脸，扩 1.45 倍）
        try:
            import cv2
            p = os.path.join(THUMB_DIR, keys[bi][:2], keys[bi] + "_1280.jpg")
            img = cv2.imread(p)
            if img is not None:
                H, W = img.shape[:2]
                side = max(cx2 - cx1, cy2 - cy1) * 1.45
                mx, my = (cx1 + cx2) / 2, (cy1 + cy2) / 2
                a1 = int(max(0, mx - side / 2)); b1 = int(max(0, my - side / 2))
                a2 = int(min(W, mx + side / 2)); b2 = int(min(H, my + side / 2))
                crop = img[b1:b2, a1:a2]
                if crop.size:
                    crop = cv2.resize(crop, (200, 200), interpolation=cv2.INTER_AREA)
                    cv2.imwrite(os.path.join(FACE_DIR, f"{pid}.jpg"), crop, [cv2.IMWRITE_JPEG_QUALITY, 86])
        except Exception as e:
            print("crop err", pid, e)
        out += 1
    conn.executemany("UPDATE faces SET person_id=? WHERE id=?", upd)
    conn.commit()
    print(f"persons written: {out} (photos>={a.min_photos})")
    sz = sorted([int(photos_per[c_]) for c_ in order if photos_per[c_] >= a.min_photos], reverse=True)
    print("top photos:", sz[:20])

    # 清掉多余的旧封面
    for f in os.listdir(FACE_DIR):
        if f.startswith(".") or not f.endswith(".jpg"):
            continue
        try:
            if int(f[:-4]) > out:
                os.remove(os.path.join(FACE_DIR, f))
        except Exception:
            pass


if __name__ == "__main__":
    main()

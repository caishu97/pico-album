#!/usr/bin/env python3
"""按名字合并重复人物（同名 person 合并到照片最多的那个）。

用法：
  python merge.py                        # 读取 pname.cgi + cache/album.db，实际合并
  python merge.py --dry                  # 只打印将要合并的组
  python merge.py --pairs 103=1,135=1    # 手动指定合并（src=dst，可多个）
  python merge.py --names /path/j.jsonl  # 从文件读名字（而不是 CGI）
  python merge.py --out /tmp/names.jsonl # 输出清理后的名字文件（去掉被合并的 id）

合并后需要重新 render：./target/release/album render
"""
import argparse, json, os, sqlite3, sys, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DB = os.path.join(ROOT, "cache", "album.db")
THUMB_DIR = os.path.join(ROOT, "site", "thumbs")
FACE_DIR = os.path.join(ROOT, "site", "faces")
CGI = "http://127.0.0.1:18091/apps/photo/pname.cgi"


def load_names(path=None):
    if path:
        txt = open(path, encoding="utf-8").read()
    else:
        txt = urllib.request.urlopen(CGI, timeout=5).read().decode("utf-8")
    names = {}
    for line in txt.splitlines():
        try:
            v = json.loads(line)
            if isinstance(v.get("id"), int) and (v.get("name") or "").strip():
                names[v["id"]] = v["name"].strip()
        except Exception:
            pass
    return names


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--db", default=DB)
    ap.add_argument("--names", default=None)
    ap.add_argument("--pairs", default="")
    ap.add_argument("--dry", action="store_true")
    ap.add_argument("--out", default=None)
    a = ap.parse_args()

    conn = sqlite3.connect(a.db)
    persons = conn.execute("SELECT id, name, photos FROM persons").fetchall()
    photos = {pid: ph for pid, _, ph in persons}
    names = load_names(a.names)

    groups = {}  # canon_id -> [other ids]
    if a.pairs:
        for p in a.pairs.split(","):
            src, dst = p.split("=")
            src, dst = int(src), int(dst)
            if src == dst or src not in photos or dst not in photos:
                print(f"skip pair {p}")
                continue
            # 以 dst 为基准（若 dst 本身被并到别处，chase 一次）
            groups.setdefault(dst, []).append(src)
    else:
        byname = {}
        for pid, nm in names.items():
            if pid in photos:
                byname.setdefault(nm, []).append(pid)
        for nm, ids in byname.items():
            if len(ids) < 2:
                continue
            ids = sorted(ids, key=lambda i: (-photos[i], i))
            groups[ids[0]] = ids[1:]

    if not groups:
        print("nothing to merge")
        return

    # 处理链式指向（a->b, b->c）
    changed = True
    while changed:
        changed = False
        for dst in list(groups):
            for i, o in enumerate(groups[dst]):
                if o in groups:  # o 自己也作为 dst
                    sub = groups.pop(o)
                    groups[dst][i:i + 1] = sub
                    changed = True
                    break
            if changed:
                break

    # 展开 + 去重
    norm = {}
    for dst, srcs in groups.items():
        flat = set()
        for s in srcs:
            if s != dst:
                flat.add(s)
        norm[dst] = sorted(flat)

    for dst, srcs in norm.items():
        print(f"{names.get(dst, dst)}: [{dst}({photos[dst]}张)] <- " +
              ", ".join(f"{s}({photos.get(s, 0)}张)" for s in srcs))

    if a.dry:
        return

    import cv2
    import numpy as np
    merged_ids = set()
    for dst, srcs in norm.items():
        all_ids = [dst] + srcs
        q = ",".join("?" * len(all_ids))
        conn.execute(f"UPDATE faces SET person_id=? WHERE person_id IN ({q})", [dst] + all_ids)
        nf = conn.execute("SELECT COUNT(*) FROM faces WHERE person_id=?", (dst,)).fetchone()[0]
        nph = conn.execute("SELECT COUNT(DISTINCT media_id) FROM faces WHERE person_id=?", (dst,)).fetchone()[0]
        # 封面：取 score*sqrt(w*h) 最大的一张
        r = conn.execute("""SELECT id, key, x1, y1, x2, y2 FROM faces WHERE person_id=?
                            ORDER BY score * sqrt((x2-x1)*(y2-y1)+1e-6) DESC LIMIT 1""", (dst,)).fetchone()
        if r:
            fid, key, x1, y1, x2, y2 = r
            conn.execute("""UPDATE persons SET faces=?, photos=?, cover_face=?, cover_key=?,
                            x1=?, y1=?, x2=?, y2=? WHERE id=?""",
                         (nf, nph, fid, key, x1, y1, x2, y2, dst))
            try:
                p = os.path.join(THUMB_DIR, key[:2], key + "_1280.jpg")
                img = cv2.imread(p)
                if img is not None:
                    H, W = img.shape[:2]
                    side = max(x2 - x1, y2 - y1) * 1.45
                    mx, my = (x1 + x2) / 2, (y1 + y2) / 2
                    a1 = int(max(0, mx - side / 2)); b1 = int(max(0, my - side / 2))
                    a2 = int(min(W, mx + side / 2)); b2 = int(min(H, my + side / 2))
                    crop = img[b1:b2, a1:a2]
                    if crop.size:
                        crop = cv2.resize(crop, (200, 200), interpolation=cv2.INTER_AREA)
                        cv2.imwrite(os.path.join(FACE_DIR, f"{dst}.jpg"), crop, [cv2.IMWRITE_JPEG_QUALITY, 86])
            except Exception as e:
                print("crop err", dst, e)
        for s in srcs:
            conn.execute("DELETE FROM persons WHERE id=?", (s,))
            merged_ids.add(s)
            fp = os.path.join(FACE_DIR, f"{s}.jpg")
            if os.path.exists(fp):
                os.remove(fp)
    conn.commit()
    print(f"merged {len(norm)} groups, {len(merged_ids)} ids removed, persons now:",
          conn.execute("SELECT COUNT(*) FROM persons").fetchone()[0])

    out = a.out or "/tmp/names_after_merge.jsonl"
    lines = [json.dumps({"id": pid, "name": nm}, ensure_ascii=False)
             for pid, nm in sorted(names.items()) if pid not in merged_ids and pid in {r[0] for r in conn.execute("SELECT id FROM persons")}]
    open(out, "w", encoding="utf-8").write("\n".join(lines) + "\n")
    print("names file:", out, len(lines), "lines")


if __name__ == "__main__":
    main()
